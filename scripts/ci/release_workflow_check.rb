#!/usr/bin/env ruby
# Guards the release workflow: where signing secrets are visible and when the signing gate runs.
#   scripts/ci/release_workflow_check.rb [workflow-dir]
require "yaml"

dir = ARGV[0] || File.expand_path("../../.github/workflows", __dir__)
errors = []
SECRET = /\bsecrets\.\w+/.freeze
# A secret passed as a value, not reduced to "is it set".
SECRET_VALUE = /\A\$\{\{\s*secrets\.\w+\s*\}\}\z/.freeze

workflows = Dir[File.join(dir, "*.yml")].sort.to_h { |path| [File.basename(path), YAML.load_file(path)] }

workflows.each do |file, workflow|
  errors << "#{file}: workflow-level env holds a secret" if workflow["env"].to_s.match?(SECRET)
  workflow.fetch("jobs").each do |job_name, job|
    errors << "#{file}: job #{job_name}: job-level env holds a secret" if job["env"].to_s.match?(SECRET)
    Array(job["steps"]).each do |step|
      label = "#{file}: job #{job_name}: step #{step["name"] || step["uses"] || step["run"]}"
      uses = step["uses"]
      if uses && !uses.start_with?("./") && !uses.match?(/@\h{40}\z/)
        errors << "#{label}: action is not pinned to a commit SHA"
      end
      run = step["run"].to_s
      values = (step["env"] || {}).select { |_, value| value.to_s.match?(SECRET_VALUE) }
      # What the step runs: its own text and the repository scripts it names.
      code = run + run.scan(%r{(?:scripts|packaging)/[\w/]+\.sh}).map do |script|
        path = File.expand_path("../../#{script}", __dir__)
        File.file?(path) ? File.read(path) : ""
      end.join
      values.each_key do |name|
        errors << "#{label}: holds #{name} but never reads it" unless code.include?(name)
      end
      next if file != "release.yml" || values.empty?

      builds = run.match?(/\bcargo\s/) ||
               run.scan(/^.*scripts\/package_\w+\.sh.*$/).any? { |line| !"#{run[0, run.index(line)][-200..] || run[0, run.index(line)]}#{line}".include?("SKIP_BUILD=1") }
      errors << "#{label}: compiles with a secret in its environment" if builds
    end
  end
end

# The `if:` of a step for one event, evaluated. Only the terms the release workflow uses are known.
def runs?(condition, event:, ref:, inputs:)
  expression = condition.to_s.sub(/\A\$\{\{(.*)\}\}\z/m, '\1')
  expression = expression.gsub(/startsWith\(github\.ref, '([^']*)'\)/) { ref.start_with?(Regexp.last_match(1)).to_s }
  expression = expression.gsub("github.event_name", event.inspect)
  expression = expression.gsub(/inputs\.(\w+)/) { inputs[Regexp.last_match(1)].inspect }
  unless expression.gsub(/'[^']*'|"[^"]*"|\btrue\b|\bfalse\b|\bnil\b|&&|\|\||[!=]=|[!()\s]/, "").empty?
    raise "cannot evaluate: #{condition}"
  end

  !!eval(expression) # rubocop:disable Security/Eval -- only the tokens checked above
end

release = workflows.fetch("release.yml")
steps = release.fetch("jobs").values.flat_map { |job| Array(job["steps"]) }
gate = steps.find { |step| step["name"] == "Release signing gate" }
publish = steps.find { |step| step["name"] == "Publish GitHub release" }
if gate.nil? || publish.nil?
  errors << "release.yml: the signing gate or the publish step is missing"
else
  events = [["push", {}]] + [true, false].product([true, false]).map do |dry_run, unsigned|
    ["workflow_dispatch", { "dry_run" => dry_run, "allow_unsigned" => unsigned }]
  end
  events.product(["refs/tags/v1.2.3", "refs/tags/other", "refs/heads/main"]).each do |(event, inputs), ref|
    context = { event: event, ref: ref, inputs: inputs }
    next unless runs?(publish["if"], **context)

    at = "#{event} #{ref} #{inputs}"
    errors << "release.yml: publishes from a ref that is not a version tag: #{at}" unless ref.start_with?("refs/tags/v")
    next if inputs["allow_unsigned"] == true || runs?(gate["if"], **context)

    errors << "release.yml: publishes without the signing gate: #{at}"
  end
end

errors.each { |error| warn "release_workflow_check: FAIL: #{error}" }
exit 1 unless errors.empty?
puts "release_workflow_check: ok"
