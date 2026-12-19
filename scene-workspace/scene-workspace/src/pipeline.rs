pub fn run(input: &str) -> usize {
    input.lines().filter(|line| !line.trim().is_empty()).count()
}
