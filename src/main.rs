use std::{collections::HashMap, io, process};

use backtrace::Backtrace;
use serde_json::{json, Result, Value};

use jsonschema::{Draft, Evaluation, Registry, Retrieve, Uri, Validator};

struct InMemoryRetriever {
    registry: serde_json::Value,
}

impl Retrieve for InMemoryRetriever {
    fn retrieve(
        &self,
        uri: &Uri<String>,
    ) -> std::result::Result<serde_json::Value, Box<dyn std::error::Error + Send + Sync>> {
        Ok(self.registry[uri.as_str()].to_owned())
    }
}

fn keyword_of(schema_location: &str) -> (String, &str) {
    let fragment = schema_location
        .split_once('#')
        .map_or(schema_location, |(_, fragment)| fragment);
    let keyword = fragment.rsplit('/').next().unwrap_or_default();
    (format!("#{fragment}"), keyword)
}

fn annotations(evaluation: &Evaluation) -> Vec<Value> {
    let mut annotations = vec![];
    for entry in evaluation.iter_annotations() {
        let (keyword_location, keyword) = keyword_of(entry.schema_location);
        let annotation = entry.annotations.value();
        let instance_location = entry.instance_location.as_str();

        match annotation.as_object() {
            Some(collected) if keyword != "contentSchema" => {
                annotations.extend(collected.iter().map(|(keyword, annotation)| {
                    json!({
                        "keyword": keyword,
                        "instanceLocation": instance_location,
                        "keywordLocation": format!("{keyword_location}/{keyword}"),
                        "annotation": annotation,
                    })
                }))
            }
            _ => annotations.push(json!({
                "keyword": keyword,
                "instanceLocation": instance_location,
                "keywordLocation": keyword_location,
                "annotation": annotation,
            })),
        }
    }
    annotations
}

fn test_result(compiled: &Validator, instance: &Value, output: &str) -> Value {
    if output == "annotations" {
        let evaluation = compiled.evaluate(instance);
        json!({
            "valid": evaluation.flag().valid,
            "annotations": annotations(&evaluation),
        })
    } else {
        json!({"valid": compiled.is_valid(instance)})
    }
}

fn build(draft: Draft, case: &Value) -> std::result::Result<Validator, Box<dyn std::error::Error>> {
    let resources = &case["registry"];
    let registry = Registry::new()
        .draft(draft)
        .retriever(InMemoryRetriever {
            registry: resources.to_owned(),
        })
        .extend(resources.as_object().into_iter().flatten())?
        .prepare()?;
    let compiled = jsonschema::options()
        .with_draft(draft)
        .with_registry(&registry)
        .build(&case["schema"])?;
    Ok(compiled)
}

fn main() -> Result<()> {
    let dialects = HashMap::from([
        (
            String::from("https://json-schema.org/draft/2020-12/schema"),
            Draft::Draft202012,
        ),
        (
            String::from("https://json-schema.org/draft/2019-09/schema"),
            Draft::Draft201909,
        ),
        (
            String::from("http://json-schema.org/draft-07/schema#"),
            Draft::Draft7,
        ),
        (
            String::from("http://json-schema.org/draft-06/schema#"),
            Draft::Draft6,
        ),
        (
            String::from("http://json-schema.org/draft-04/schema#"),
            Draft::Draft4,
        ),
    ]);

    let mut started = false;
    let mut draft = Draft::Draft202012;

    for line in io::stdin().lines() {
        let request: serde_json::Value = serde_json::from_str(&line.expect("No input!"))?;
        match request["cmd"].as_str().expect("Bad command!") {
            "start" => {
                let osinfo = os_info::get();
                started = true;
                if request["version"] != 1 {
                    panic!("Not version 1!")
                };
                let response = json!({
                    "version": 1,
                    "implementation": {
                        "language": "rust",
                        "name": "jsonschema",
                        "version": env!("JSONSCHEMA_VERSION"),
                        "homepage": "https://docs.rs/jsonschema",
                        "documentation": "https://docs.rs/jsonschema",
                        "issues": "https://github.com/Stranger6667/jsonschema-rs/issues",
                        "source": "https://github.com/Stranger6667/jsonschema-rs",

                        "dialects": [
                            "https://json-schema.org/draft/2020-12/schema",
                            "https://json-schema.org/draft/2019-09/schema",
                            "http://json-schema.org/draft-07/schema#",
                            "http://json-schema.org/draft-06/schema#",
                            "http://json-schema.org/draft-04/schema#",
                        ],
                        "os": osinfo.os_type(),
                        "os_version": osinfo.version().to_string(),
                        "language_version": rustc_version_runtime::version().to_string(),
                    },
                });
                println!("{}", response);
            }
            "dialect" => {
                if !started {
                    panic!("Not started!")
                };
                let dialect = request["dialect"].as_str().expect("Bad dialect!");
                draft = *dialects.get(dialect).expect("No such draft!");
                let response = json!({"ok": true});
                println!("{}", response);
            }
            "run" => {
                if !started {
                    panic!("Not started!")
                };
                let case = &request["case"];

                let response = match build(draft, case) {
                    Ok(compiled) => {
                        let output = request
                            .get("output")
                            .and_then(Value::as_str)
                            .unwrap_or("flag");
                        let results: Vec<_> = case["tests"]
                            .as_array()
                            .expect("Invalid tests!")
                            .iter()
                            .map(|test| test_result(&compiled, &test["instance"], output))
                            .collect();
                        json!({"seq": &request["seq"], "results": &results})
                    }
                    Err(error) => json!({
                        "errored": true,
                        "seq": &request["seq"],
                        "context": {
                            "message": format!("{:?}", error),
                            "traceback": format!("{:?}", Backtrace::new()),
                        },
                    }),
                };
                println!("{}", response);
            }
            "stop" => {
                if !started {
                    panic!("Not started!")
                };
                process::exit(0);
            }
            _ => panic!("Unknown command"),
        }
    }
    Ok(())
}
