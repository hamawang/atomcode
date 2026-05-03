# Java → Rust Mapping Reference (for inline commenting)

This document defines the canonical Java-to-Rust terminology mappings used when annotating AtomCode's Rust source files. All agents MUST use these exact phrases.

## Core Type Mappings

| Rust Construct | Java Equivalent | Inline Comment Phrase |
|---------------|-----------------|----------------------|
| `struct` | `class` / POJO / VO | `// Like Java class: ...` |
| `trait` | `interface` | `// Like Java interface: ...` |
| `impl Trait for Type` | `class X implements Interface` | `// Like Java implements: ...` |
| `impl Type` (no trait) | class method body | `// Like Java class method: ...` |
| `Vec<T>` | `ArrayList<T>` | `// Like Java ArrayList<T>` |
| `HashMap<K,V>` | `HashMap<K,V>` | `// Like Java HashMap<K,V>` |
| `HashSet<T>` | `HashSet<T>` | `// Like Java HashSet<T>` |
| `Option<T>` | `Optional<T>` | `// Like Java Optional<T>` |
| `Result<T, E>` | `throws` / checked exception | `// Like Java checked exception (try-catch)` |
| `Box<dyn Trait>` | interface reference (heap) | `// Like Java interface reference (dynamic dispatch)` |
| `Arc<T>` | shared reference (no GC) | `// Like Java shared reference (thread-safe, ref-counted)` |
| `RwLock<T>` | `ReentrantReadWriteLock` | `// Like Java ReadWriteLock` |
| `Mutex<T>` | `synchronized` block | `// Like Java synchronized` |
| `String` | `String` (owned) | `// Like Java String` |
| `&str` | `String` (borrowed) | `// Like Java String reference (borrowed, immutable)` |
| `&T` | `T` (borrowed reference) | `// Like Java reference (borrowed, immutable)` |
| `&mut T` | `T` (mutable reference) | `// Like Java mutable reference` |

## Control Flow

| Rust | Java | Comment Phrase |
|------|------|---------------|
| `if let Some(x) = opt` | `if (opt.isPresent()) { var x = opt.get(); }` | `// Like Java: if (optional.isPresent())` |
| `match` | `switch` (exhaustive) | `// Like Java switch expression (exhaustive)` |
| `?` operator | `throw` or re-throw | `// Like Java: throw on error (propagates Result::Err)` |
| `return Err(...)` | `throw new Exception(...)` | `// Like Java: throw exception` |
| `for item in iter` | `for (T item : collection)` | `// Like Java for-each loop` |
| `while let Some(x) = rx.recv().await` | `while ((x = queue.poll()) != null)` | `// Like Java: poll from BlockingQueue` |

## Visibility / Access

| Rust | Java | Comment Phrase |
|------|------|---------------|
| `pub` | `public` | `// Like Java public` |
| (default private) | `private` | `// Like Java private (Rust default)` |
| `pub(crate)` | package-private | `// Like Java package-private` |
| `pub(super)` | `protected` | `// Like Java protected` |

## Ownership & Lifetimes

| Rust | Java | Comment Phrase |
|------|------|---------------|
| `'a` lifetime | GC / scope guarantee | `// Lifetime annotation: guarantees reference is valid` |
| `'static` | static / `String` constant pool | `// Like Java: lives for entire program duration` |
| `Clone::clone()` | `.clone()` | `// Like Java clone()` |
| `Drop::drop()` | `try-with-resources` / `finalize()` | `// Like Java try-with-resources AutoCloseable` |
| `Copy` trait | primitive copy semantics | `// Like Java primitive (copy by value, not reference)` |

## Async / Concurrency

| Rust | Java | Comment Phrase |
|------|------|---------------|
| `async fn` | `CompletableFuture<T> method()` | `// Like Java: returns CompletableFuture` |
| `.await` | `.get()` (non-blocking) | `// Like Java: await CompletableFuture without blocking thread` |
| `tokio::spawn(task)` | `executorService.submit(task)` | `// Like Java: submit to ExecutorService` |
| `mpsc::channel()` | `LinkedBlockingQueue` | `// Like Java: BlockingQueue (multi-producer, single-consumer)` |
| `mpsc::unbounded_channel()` | `ConcurrentLinkedQueue` | `// Like Java: unbounded concurrent queue` |
| `CancellationToken` | `Future.cancel()` / interruption | `// Like Java: cancellation token for async tasks` |

## Derive Macros (Code Generation)

| Rust | Java | Comment Phrase |
|------|------|---------------|
| `#[derive(Debug)]` | `toString()` (auto-gen) | `// Like Java Lombok @ToString` |
| `#[derive(Clone)]` | `clone()` (auto-gen) | `// Like Java Lombok @With / clone()` |
| `#[derive(Serialize, Deserialize)]` | Jackson `@JsonProperty` | `// Like Java Jackson serialization annotations` |
| `#[derive(Default)]` | no-arg constructor | `// Like Java: default constructor (all fields to default)` |
| `#[derive(PartialEq, Eq)]` | `equals()` / `hashCode()` | `// Like Java: auto-generated equals() and hashCode()` |
| `#[derive(Hash)]` | `hashCode()` | `// Like Java: auto-generated hashCode()` |
| `#[serde(default)]` | `@JsonInclude(Include.NON_NULL)` | `// Like Java: use default if deserializing missing field` |

## Pattern Matching

| Rust | Java | Comment Phrase |
|------|------|---------------|
| `Some(x)` | `Optional.of(x)` | `// Some: like Optional.of(value)` |
| `None` | `Optional.empty()` | `// None: like Optional.empty()` |
| `Ok(value)` | return value | `// Ok: like returning value (no exception)` |
| `Err(e)` | `throw e` | `// Err: like throwing an exception` |

## Module System

| Rust | Java | Comment Phrase |
|------|------|---------------|
| `mod foo;` | `package com.foo;` | `// Like Java: declares module/package foo` |
| `use crate::foo::Bar;` | `import com.foo.Bar;` | `// Like Java: import statement` |
| `use super::*;` | `import parent.*;` | `// Like Java: import from parent package` |
| `pub use Foo;` | re-export | `// Like Java: re-export public type` |

## Comment Style Rules

1. Place `//` comments BEFORE the construct, on their own line
2. NEVER use `///` doc comments (those affect `cargo doc` output)
3. NEVER use `/* */` block comments
4. One explanatory comment per non-trivial construct
5. Focus on Rust constructs that differ from Java
6. Use the exact phrases from this reference
