//! Multimodal (image) support for LLM chat messages.
//!
//! Handles decoding, encoding, and attaching images to chat messages.
//! Supports JPEG, PNG, GIF, WebP formats via `reqwest`'s built-in
//! multipart support.

pub mod decoder;
