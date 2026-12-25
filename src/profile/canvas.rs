//! Local, explicit opt-in. Never write the source note or user-entered text.
use super::*;
use serde_json::{Value, json};

const FILE: &str = "canvas-style.json";
const ERROR: &str = "Не удалось сохранить вид текстовой области";

fn clean(input: &Value) -> Value {
    let mut style = json!({});
    for key in ["frameBorder", "frameBackground"] {
        if let Some(color) = input[key].as_str()
            && (color == "none"
                || color
                    .strip_prefix('#')
                    .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())))
        {
            style[key] = color.into();
        }
    }
    if let Some(size) = input["fontSize"]
        .as_f64()
        .filter(|n| (8.0..=128.).contains(n))
    {
        style["fontSize"] = size.into();
    }
    style
}
impl Profile {
    fn canvas_bytes(&self) -> Result<Option<Vec<u8>>> {
        let dir = self.personal.parent().ok_or(ROOT)?;
        match Directory::root(dir).and_then(|d| d.bytes(FILE.as_ref(), 1024)) {
            Ok(data) => Ok(Some(data)),
            Err(MISSING) => Ok(None),
            Err(_) => Err(ERROR),
        }
    }
    pub fn canvas_style(&self) -> Value {
        self.canvas_bytes()
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .map(|v| clean(&v))
            .unwrap_or_else(|| json!({}))
    }
    pub fn set_canvas_style(&self, element: &Value) -> Result<()> {
        let path = self.personal.with_file_name(FILE);
        let digest = self.canvas_bytes()?.map(|s| Sha256::digest(s).into());
        atomic_file::write_limited(&path, clean(element).to_string().as_bytes(), digest, 1024)
            .map_err(|_| ERROR)
    }
}
#[test]
fn keep_only_opted_in_style_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let load = || Profile::load_in(tmp.path()).unwrap();
    assert_eq!(load().canvas_style(), json!({}));
    load().set_canvas_style(&json!({"body":["not public"],"frameBorder":"none","frameBackground":"#2e2e2e","fontSize":18})).unwrap();
    let bytes = fs::read_to_string(tmp.path().join(FILE)).unwrap();
    assert!(!bytes.contains("not public"));
    assert_eq!(load().canvas_style()["frameBorder"], "none");
    load()
        .set_canvas_style(&json!({"frameBackground":"invalid"}))
        .unwrap();
    assert_eq!(load().canvas_style(), json!({}));
}
