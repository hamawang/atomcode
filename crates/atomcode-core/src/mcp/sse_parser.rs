//! Server-Sent Events (SSE) stream parser for MCP HTTP transports.

use anyhow::Result;
use tokio_util::bytes::Bytes;
use futures::stream::Stream;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: String,
    pub data: String,
    pub id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::stream::{self, StreamExt};

    fn bytes_stream(input: &[u8]) -> impl Stream<Item = Result<Bytes, std::io::Error>> {
        let chunk = Bytes::copy_from_slice(input);
        stream::iter(vec![Ok::<Bytes, std::io::Error>(chunk)])
    }

    #[tokio::test]
    async fn parse_simple_event() {
        let input = b"data: hello\n\n";
        let mut events = Box::pin(parse_sse_stream(bytes_stream(input)));
        let evt = events.next().await.unwrap().unwrap();
        assert_eq!(evt.event, "message");
        assert_eq!(evt.data, "hello");
        assert_eq!(evt.id, None);
        assert!(events.next().await.is_none(), "stream should be exhausted");
    }
}
