use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum ChatTemplate {
    Llama3,
    Mistral,
    ChatML,
    None,
}

impl ChatTemplate {
    pub fn apply(&self, messages: &[ChatMessage]) -> String {
        match self {
            ChatTemplate::Llama3 => self.apply_llama3(messages),
            ChatTemplate::Mistral => self.apply_mistral(messages),
            ChatTemplate::ChatML => self.apply_chatml(messages),
            ChatTemplate::None => self.apply_none(messages),
        }
    }

    fn apply_llama3(&self, messages: &[ChatMessage]) -> String {
        let mut prompt = String::from("<|begin_of_text|>");
        for msg in messages {
            let role = match msg.role {
                ChatRole::System => "system",
                ChatRole::User => "user",
                ChatRole::Assistant => "assistant",
            };
            prompt.push_str(&format!("<|start_header_id|>{role}<|end_header_id|>\n\n{}<|eot_id|>", msg.content));
        }
        prompt.push_str("<|start_header_id|>assistant<|end_header_id|>\n\n");
        prompt
    }

    fn apply_mistral(&self, messages: &[ChatMessage]) -> String {
        let mut prompt = String::new();
        for msg in messages {
            match msg.role {
                ChatRole::System => prompt.push_str(&format!("<<SYS>>\n{}\n<</SYS>>\n\n", msg.content)),
                ChatRole::User => prompt.push_str(&format!("[INST] {} [/INST]", msg.content)),
                ChatRole::Assistant => prompt.push_str(&format!(" {} ", msg.content)),
            }
        }
        prompt
    }

    fn apply_chatml(&self, messages: &[ChatMessage]) -> String {
        let mut prompt = String::new();
        for msg in messages {
            let role = match msg.role {
                ChatRole::System => "system",
                ChatRole::User => "user",
                ChatRole::Assistant => "assistant",
            };
            prompt.push_str(&format!("<|im_start|>{role}\n{}<|im_end|>\n", msg.content));
        }
        prompt.push_str("<|im_start|>assistant\n");
        prompt
    }

    fn apply_none(&self, messages: &[ChatMessage]) -> String {
        messages.last().map(|m| m.content.clone()).unwrap_or_default()
    }
}
