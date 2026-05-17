use serde_json::{Map, Value};

const TOOL_NAME_MAX_LENGTH: usize = 64;
const TOOL_DESCRIPTION_MAX_LENGTH: usize = 10000;

pub fn sanitize_json_schema(schema: &Value) -> Value {
    match schema {
        Value::Object(map) => {
            let mut result = Map::new();
            for (key, value) in map {
                if key == "required" {
                    if let Value::Array(arr) = value {
                        if arr.is_empty() {
                            continue;
                        }
                    }
                }
                if key == "additionalProperties" {
                    continue;
                }

                if key == "properties" {
                    if let Value::Object(props) = value {
                        let mut new_props = Map::new();
                        for (k, v) in props {
                            new_props.insert(k.clone(), sanitize_json_schema(v));
                        }
                        result.insert(key.clone(), Value::Object(new_props));
                        continue;
                    }
                }

                match value {
                    Value::Object(_) => {
                        result.insert(key.clone(), sanitize_json_schema(value));
                    }
                    Value::Array(arr) => {
                        let new_arr: Vec<Value> = arr
                            .iter()
                            .map(|item| {
                                if item.is_object() {
                                    sanitize_json_schema(item)
                                } else {
                                    item.clone()
                                }
                            })
                            .collect();
                        result.insert(key.clone(), Value::Array(new_arr));
                    }
                    _ => {
                        result.insert(key.clone(), value.clone());
                    }
                }
            }
            Value::Object(result)
        }
        _ => schema.clone(),
    }
}

pub fn validate_tool_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Tool name cannot be empty".to_string());
    }
    if name.len() > TOOL_NAME_MAX_LENGTH {
        return Err(format!(
            "Tool name '{}' is too long ({} chars > {} max). Kiro API rejects tool names over {} characters.",
            name,
            name.len(),
            TOOL_NAME_MAX_LENGTH,
            TOOL_NAME_MAX_LENGTH
        ));
    }
    Ok(())
}

pub struct ProcessedTools {
    pub descriptions: Vec<(String, String)>,
    pub extra_system_prompt: Option<String>,
}

pub fn process_long_descriptions(tool_names_and_descs: Vec<(String, String)>) -> ProcessedTools {
    let limit = std::env::var("TOOL_DESCRIPTION_MAX_LENGTH")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(TOOL_DESCRIPTION_MAX_LENGTH);

    if limit == 0 {
        return ProcessedTools {
            descriptions: tool_names_and_descs,
            extra_system_prompt: None,
        };
    }

    let mut processed = Vec::new();
    let mut doc_parts: Vec<String> = Vec::new();

    for (name, description) in tool_names_and_descs {
        if description.len() <= limit {
            processed.push((name, description));
        } else {
            tracing::debug!(
                tool = %name,
                len = description.len(),
                limit = limit,
                "Tool description too long, moving to system prompt"
            );
            doc_parts.push(format!("## Tool: {}\n\n{}", name, description));
            let reference = format!(
                "[Full documentation in system prompt under '## Tool: {}']",
                name
            );
            processed.push((name, reference));
        }
    }

    let extra_system_prompt = if doc_parts.is_empty() {
        None
    } else {
        Some(format!(
            "\n\n---\n# Tool Documentation\nThe following tools have detailed documentation that couldn't fit in the tool definition.\n\n{}",
            doc_parts.join("\n\n---\n\n")
        ))
    };

    ProcessedTools {
        descriptions: processed,
        extra_system_prompt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_sanitize_removes_empty_required() {
        let input =
            json!({"type": "object", "required": [], "properties": {"x": {"type": "string"}}});
        let result = sanitize_json_schema(&input);
        assert!(result.get("required").is_none());
    }

    #[test]
    fn test_sanitize_keeps_nonempty_required() {
        let input = json!({"type": "object", "required": ["x"]});
        let result = sanitize_json_schema(&input);
        assert_eq!(result.get("required").unwrap(), &json!(["x"]));
    }

    #[test]
    fn test_sanitize_removes_additional_properties() {
        let input = json!({"type": "object", "additionalProperties": false});
        let result = sanitize_json_schema(&input);
        assert!(result.get("additionalProperties").is_none());
    }

    #[test]
    fn test_sanitize_recursive() {
        let input = json!({
            "properties": {
                "nested": {
                    "additionalProperties": false,
                    "required": [],
                    "type": "object"
                }
            }
        });
        let result = sanitize_json_schema(&input);
        let nested = result.get("properties").unwrap().get("nested").unwrap();
        assert!(nested.get("additionalProperties").is_none());
        assert!(nested.get("required").is_none());
    }

    #[test]
    fn test_validate_tool_name() {
        assert!(validate_tool_name("get_weather").is_ok());
        assert!(validate_tool_name("").is_err());
        assert!(validate_tool_name(&"a".repeat(65)).is_err());
        assert!(validate_tool_name(&"a".repeat(64)).is_ok());
    }

    #[test]
    fn test_process_long_descriptions_short() {
        let tools = vec![("my_tool".to_string(), "Short description".to_string())];
        let result = process_long_descriptions(tools);
        assert_eq!(result.descriptions[0].1, "Short description");
        assert!(result.extra_system_prompt.is_none());
    }

    #[test]
    fn test_process_long_descriptions_long() {
        let long_desc = "x".repeat(10001);
        let tools = vec![("my_tool".to_string(), long_desc.clone())];
        let result = process_long_descriptions(tools);
        assert!(result.descriptions[0]
            .1
            .contains("Full documentation in system prompt"));
        assert!(result.extra_system_prompt.is_some());
        let extra = result.extra_system_prompt.unwrap();
        assert!(extra.contains("## Tool: my_tool"));
        assert!(extra.contains(&long_desc));
    }
}
