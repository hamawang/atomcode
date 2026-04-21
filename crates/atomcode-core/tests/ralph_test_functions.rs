// Ralph Loop Test Functions

/// Creates a greeting message
/// 
/// # Arguments
/// * `name` - The name to greet
/// 
/// # Returns
/// A greeting string "Hello, {name}!"
pub fn greet(name: &str) -> String {
    format!("Hello, {}!", name)
}

/// Creates a farewell message
/// 
/// # Arguments
/// * `name` - The name to bid farewell
/// 
/// # Returns
/// A farewell string "Goodbye, {name}!"
pub fn farewell(name: &str) -> String {
    format!("Goodbye, {}!", name)
}

/// Adds two numbers together
/// 
/// # Arguments
/// * `a` - First number
/// * `b` - Second number
/// 
/// # Returns
/// The sum of a and b
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_greet() {
        assert_eq!(greet("World"), "Hello, World!");
        assert_eq!(greet("Alice"), "Hello, Alice!");
        assert_eq!(greet(""), "Hello, !");
    }

    #[test]
    fn test_farewell() {
        assert_eq!(farewell("World"), "Goodbye, World!");
        assert_eq!(farewell("Alice"), "Goodbye, Alice!");
        assert_eq!(farewell(""), "Goodbye, !");
    }

    #[test]
    fn test_add() {
        assert_eq!(add(1, 2), 3);
        assert_eq!(add(-1, 1), 0);
        assert_eq!(add(0, 0), 0);
        assert_eq!(add(-5, -3), -8);
    }
}