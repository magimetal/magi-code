use super::*;

#[test]
fn primary_agent_none_preserves_main_prompt() {
    let agent = base_agent();
    let before = agent.system_prompt().to_string();
    let after = append_primary_agent_to_main_prompt(agent, None);
    assert_eq!(after.system_prompt(), before);
}

#[test]
fn selected_primary_agent_appends_to_provider_parent_prompt() {
    let before = base_agent().system_prompt().to_string();
    let after = append_primary_agent_to_main_prompt(base_agent(), Some(&profile()));
    let expected = format!(
        "{before}\n\n<Your-Role Persona=TARS>\nYou must always follow the instructions of your assigned persona:\nPRIMARY BODY\n</Your-Role>"
    );
    assert_eq!(after.system_prompt(), expected);
}
