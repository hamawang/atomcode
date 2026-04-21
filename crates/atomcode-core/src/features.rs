/// 返回问候语 "Hello, {name}!"
pub fn greet(name: &str) -> String {
    format!("Hello, {}!", name)
}

/// 返回告别语 "Goodbye, {name}!"
pub fn farewell(name: &str) -> String {
    format!("Goodbye, {}!", name)
}

/// 返回两个数字的和
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_greet() {
        assert_eq!(greet("World"), "Hello, World!");
        assert_eq!(greet("AtomCode"), "Hello, AtomCode!");
    }

    #[test]
    fn test_farewell() {
        assert_eq!(farewell("World"), "Goodbye, World!");
        assert_eq!(farewell("AtomCode"), "Goodbye, AtomCode!");
    }

    #[test]
    fn test_add() {
        assert_eq!(add(1, 2), 3);
        assert_eq!(add(-1, 1), 0);
        assert_eq!(add(0, 0), 0);
    }
}