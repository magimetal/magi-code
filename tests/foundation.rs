use magi_code::{
    context::{estimate_messages_tokens, usage_input_tokens},
    ChatMessage, Usage,
};

#[test]
fn context_public_api_exposes_message_and_usage_types() {
    let messages = vec![ChatMessage::user("hello")];
    assert_eq!(estimate_messages_tokens(&messages), 6);
    assert_eq!(
        usage_input_tokens(&Usage {
            input: 7,
            ..Usage::default()
        }),
        7
    );
}
