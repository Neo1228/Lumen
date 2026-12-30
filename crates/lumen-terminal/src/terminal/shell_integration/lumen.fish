# Lumen's fish integration (vendor_conf.d): prompt marks (OSC 133) and the working directory
# (OSC 7), adding only what this fish does not write itself.

# Take our folder out of XDG_DATA_DIRS so programs started here do not see it.
if set -q LUMEN_FISH_XDG_DIR
    set -l dirs (string split : -- "$XDG_DATA_DIRS")
    if set -l index (contains --index -- "$LUMEN_FISH_XDG_DIR" $dirs)
        set -e dirs[$index]
    end
    if set -q dirs[1]
        set -gx XDG_DATA_DIRS (string join : -- $dirs)
    else
        set -e XDG_DATA_DIRS
    end
    set -e LUMEN_FISH_XDG_DIR
end

status is-interactive; or return

# fish 4.0 writes A, C, D and OSC 7 itself, 4.3 also B. A user who switched fish's marks off
# (`no-mark-prompt`) gets none from us either.
set -g __lumen_marks all
if string match -qr '^4\.[0-2](\D|$)' -- $version
    set -g __lumen_marks end
else if not string match -qr '^[1-3]\.' -- $version
    set -g __lumen_marks none
end
status test-feature mark-prompt 2>/dev/null
test $status -eq 1; and set -g __lumen_marks none

function __lumen_foreign
    functions -q iterm2_prompt_mark
    or begin
        functions -q fish_prompt
        and functions fish_prompt | string match -q '*]133;*'
    end
end

function __lumen_prompt_end
    printf '\e]133;B\a'
end

function __lumen_prompt --on-event fish_prompt
    test $__lumen_marks = all
    and printf '\e]7;file://%s%s\a' $hostname (string escape --style=url -- $PWD)
    test $__lumen_marks = none; and return
    functions -q fish_prompt; or return
    # A prompt chosen later replaces the wrapper, so look before every prompt.
    if not functions fish_prompt | string match -q '*__lumen_prompt_end*'
        __lumen_foreign; and return
        functions -e __lumen_user_prompt
        functions -c fish_prompt __lumen_user_prompt
        function fish_prompt
            __lumen_user_prompt
            __lumen_prompt_end
        end
    end
    test $__lumen_marks = all; and printf '\e]133;A\a'
end

if test $__lumen_marks = all
    function __lumen_preexec --on-event fish_preexec
        __lumen_foreign; or printf '\e]133;C;cmdline_url=%s\a' (string escape --style=url -- "$argv[1]")
    end
    function __lumen_postexec --on-event fish_postexec
        set -l code $status
        __lumen_foreign; or printf '\e]133;D;%s\a' $code
    end
end
