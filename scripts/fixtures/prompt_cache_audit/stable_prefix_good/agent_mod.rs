fn build_initial_conversation(&self, prompt: &str, session: Option<&Session>) -> anyhow::Result<InitialConversation> {
    let replay = build_conversation_replay(session)?;
    let mut conversation = Vec::with_capacity(replay.items.len() + 2);
    conversation.push(ProviderConversationItem::Message(ChatMessage::system(self.system_prompt.clone())));
    conversation.extend(replay.items);
    conversation.push(ProviderConversationItem::Message(ChatMessage::user(prompt.to_string())));
    Ok(InitialConversation { conversation, session_read_diagnostics: replay.session_read_diagnostics })
}
