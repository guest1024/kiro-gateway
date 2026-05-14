use serde_json::{Map, Value};

const TOOL_NAME_MAX_LENGTH: usize = 64;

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
            "Tool name '{}' is too long ({} chars > {} max)",
            name,
            name.len(),
            TOOL_NAME_MAX_LENGTH
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_sanitize_removes_empty_required() {
        let input = json!({
            "type": "object",
            "required": [],
            "properties": {"x": {"type": "string"}}
        });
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
}
