//! An OpenAPI or Swagger document, read for showing: what the API is,
//! where it is served, its operations grouped by tag (each with its
//! parameters, the body it takes and the responses it gives), and the
//! schemas it names.
//!
//! JSON and YAML are both read into one tree that keeps the order of the
//! keys as written, so the paths and properties come out in the order of
//! the file. A `$ref` is followed where a parameter, a body or a response
//! is only a reference; a schema is shown by the name it refers to and
//! never expanded, so a schema that refers to itself is no trouble.
//!
//! Read at every change of the text while it is previewed, so whatever the
//! text is (half typed, not a spec at all) it ends in an answer, not a
//! panic.

use std::path::Path;

use serde_yaml_ng::Value;

/// How the document is written, told from the name of its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Yaml,
}

impl Format {
    /// The format of the file at `path`, if it is one a spec is written in.
    pub fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "json" => Some(Self::Json),
            "yaml" | "yml" => Some(Self::Yaml),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Spec {
    pub title: String,
    pub version: String,
    /// Which of the two it is, and its version: "OpenAPI 3.0.3".
    pub dialect: String,
    /// In Markdown, as the spec has it.
    pub description: Option<String>,
    pub servers: Vec<Server>,
    /// The operations, by tag: the tags listed at the top first, in their
    /// order, then the others as they come. An operation with several
    /// tags is under each; one with none is under "default".
    pub groups: Vec<Group>,
    pub schemas: Vec<Schema>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Server {
    pub url: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Group {
    pub name: String,
    pub description: Option<String>,
    pub operations: Vec<Operation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    Get,
    Put,
    Post,
    Delete,
    Options,
    Head,
    Patch,
    Trace,
}

impl Method {
    /// In the order a path item lists them.
    pub const ALL: [Method; 8] = [
        Method::Get,
        Method::Put,
        Method::Post,
        Method::Delete,
        Method::Options,
        Method::Head,
        Method::Patch,
        Method::Trace,
    ];

    /// As the spec writes it.
    fn key(self) -> &'static str {
        match self {
            Method::Get => "get",
            Method::Put => "put",
            Method::Post => "post",
            Method::Delete => "delete",
            Method::Options => "options",
            Method::Head => "head",
            Method::Patch => "patch",
            Method::Trace => "trace",
        }
    }

    /// As it is shown: "GET".
    pub fn name(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Put => "PUT",
            Method::Post => "POST",
            Method::Delete => "DELETE",
            Method::Options => "OPTIONS",
            Method::Head => "HEAD",
            Method::Patch => "PATCH",
            Method::Trace => "TRACE",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Operation {
    pub method: Method,
    pub path: String,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub id: Option<String>,
    pub deprecated: bool,
    /// Those of the path and its own, its own taking the place of one of
    /// the path's with the same name and place.
    pub parameters: Vec<Parameter>,
    pub body: Option<Body>,
    pub responses: Vec<Response>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Parameter {
    pub name: String,
    /// Where it goes: path, query, header, cookie (formData in Swagger).
    pub location: String,
    /// Its type, in words: "string", "integer (int64)", "Pet[]".
    pub kind: String,
    pub required: bool,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Body {
    pub description: Option<String>,
    pub required: bool,
    pub contents: Vec<Media>,
}

/// What is sent or answered as one media type.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Media {
    /// Empty when the spec does not say (Swagger with no `consumes`).
    pub media_type: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Response {
    /// "200", "4XX", "default".
    pub status: String,
    pub description: Option<String>,
    pub contents: Vec<Media>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Schema {
    pub name: String,
    pub kind: String,
    pub description: Option<String>,
    pub properties: Vec<Property>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Property {
    pub name: String,
    pub kind: String,
    pub required: bool,
    pub description: Option<String>,
}

/// How many references are followed one after the other before giving up:
/// enough for any spec, and an end to one that goes round.
const MOST_REFS: usize = 16;
/// How deep a type is described ("array of array of …").
const MOST_DEPTH: usize = 6;

/// Reads `text` as a spec. `Ok(None)` when it is JSON or YAML but not a
/// spec (no `openapi` or `swagger` at the top); `Err` says why it could
/// not be read at all.
pub fn parse(text: &str, format: Format) -> Result<Option<Spec>, String> {
    let mut root: Value = match format {
        Format::Json => serde_json::from_str(text).map_err(|error| error.to_string())?,
        Format::Yaml => serde_yaml_ng::from_str(text).map_err(|error| error.to_string())?,
    };
    // `<<: *defaults`, as YAML has it.
    if root.apply_merge().is_err() {
        return Err("A merge key (<<) could not be applied.".to_string());
    }
    Ok(read(&root))
}

/// Whether `text` looks like a spec, without reading all of it: a key
/// `openapi` or `swagger` at the start of a line (YAML) or after a quote
/// (JSON). For choosing what a preview shows; `parse` has the last word.
pub fn looks_like_spec(text: &str) -> bool {
    text.lines().take(200).any(|line| {
        let line = line.trim_start_matches(['{', ' ', '\t', '"', '\'']);
        ["openapi", "swagger"].iter().any(|key| {
            line.strip_prefix(key)
                .is_some_and(|rest| rest.trim_start_matches(['"', '\'', ' ']).starts_with(':'))
        })
    })
}

fn read(root: &Value) -> Option<Spec> {
    let dialect = match (text_at(root, "openapi"), text_at(root, "swagger")) {
        (Some(version), _) => format!("OpenAPI {version}"),
        (None, Some(version)) => format!("Swagger {version}"),
        (None, None) => return None,
    };
    let swagger = root.get("swagger").is_some() && root.get("openapi").is_none();
    let info = root.get("info");
    let title = info
        .and_then(|info| text_at(info, "title"))
        .unwrap_or_else(|| "Untitled API".to_string());
    let version = info
        .and_then(|info| text_at(info, "version"))
        .unwrap_or_default();
    let description = info.and_then(|info| text_at(info, "description"));
    let servers = if swagger {
        swagger_servers(root)
    } else {
        list(root.get("servers"))
            .iter()
            .filter_map(|server| {
                Some(Server {
                    url: text_at(server, "url")?,
                    description: text_at(server, "description"),
                })
            })
            .collect()
    };
    let mut spec = Spec {
        title,
        version,
        dialect,
        description,
        servers,
        groups: Vec::new(),
        schemas: Vec::new(),
    };
    // The tags listed at the top, in their order and with what they say.
    for tag in list(root.get("tags")) {
        if let Some(name) = text_at(tag, "name")
            && !spec.groups.iter().any(|group| group.name == name)
        {
            spec.groups.push(Group {
                name,
                description: text_at(tag, "description"),
                operations: Vec::new(),
            });
        }
    }
    for (path, item) in entries(root.get("paths")) {
        let item = follow(root, item);
        let shared = list(item.get("parameters"));
        for method in Method::ALL {
            let Some(operation) = item.get(method.key()) else {
                continue;
            };
            let read = operation_of(root, swagger, method, &path, shared, operation);
            let mut tags: Vec<String> = list(operation.get("tags"))
                .iter()
                .filter_map(scalar)
                .collect();
            if tags.is_empty() {
                tags.push("default".to_string());
            }
            tags.dedup();
            for tag in tags {
                let group = match spec.groups.iter().position(|group| group.name == tag) {
                    Some(index) => index,
                    None => {
                        spec.groups.push(Group {
                            name: tag,
                            description: None,
                            operations: Vec::new(),
                        });
                        spec.groups.len() - 1
                    }
                };
                spec.groups[group].operations.push(read.clone());
            }
        }
    }
    // A tag listed at the top that no operation has says nothing.
    spec.groups.retain(|group| !group.operations.is_empty());
    let schemas = if swagger {
        root.get("definitions")
    } else {
        root.get("components")
            .and_then(|parts| parts.get("schemas"))
    };
    spec.schemas = entries(schemas)
        .into_iter()
        .map(|(name, schema)| schema_of(root, name, schema))
        .collect();
    Some(spec)
}

/// Where a Swagger 2 API is served: its schemes, host and base path.
fn swagger_servers(root: &Value) -> Vec<Server> {
    let Some(host) = text_at(root, "host") else {
        return Vec::new();
    };
    let base = text_at(root, "basePath").unwrap_or_default();
    let mut schemes: Vec<String> = list(root.get("schemes"))
        .iter()
        .filter_map(scalar)
        .collect();
    if schemes.is_empty() {
        schemes.push("https".to_string());
    }
    schemes
        .into_iter()
        .map(|scheme| Server {
            url: format!("{scheme}://{host}{base}"),
            description: None,
        })
        .collect()
}

fn operation_of(
    root: &Value,
    swagger: bool,
    method: Method,
    path: &str,
    shared: &[Value],
    operation: &Value,
) -> Operation {
    let mut parameters: Vec<Parameter> = Vec::new();
    let mut body = None;
    for parameter in shared.iter().chain(list(operation.get("parameters"))) {
        let parameter = follow(root, parameter);
        let Some(name) = text_at(parameter, "name") else {
            continue;
        };
        let location = text_at(parameter, "in").unwrap_or_default();
        let required = flag(parameter, "required");
        let description = text_at(parameter, "description");
        if swagger && location == "body" {
            let consumes = media_types(operation, root, "consumes");
            let kind = kind_of(parameter.get("schema"), 0);
            body = Some(Body {
                description,
                required,
                contents: media_list(consumes, kind),
            });
            continue;
        }
        let kind = match parameter.get("schema") {
            Some(schema) => kind_of(Some(schema), 0),
            // Swagger 2 has the type on the parameter itself.
            None => kind_of(Some(parameter), 0),
        };
        let read = Parameter {
            name,
            location,
            kind,
            required,
            description,
        };
        // The operation's own takes the place of the path's.
        match parameters
            .iter()
            .position(|other| other.name == read.name && other.location == read.location)
        {
            Some(index) => parameters[index] = read,
            None => parameters.push(read),
        }
    }
    if !swagger && let Some(request) = operation.get("requestBody") {
        let request = follow(root, request);
        body = Some(Body {
            description: text_at(request, "description"),
            required: flag(request, "required"),
            contents: contents_of(request),
        });
    }
    let responses = entries(operation.get("responses"))
        .into_iter()
        .map(|(status, response)| {
            let response = follow(root, response);
            let contents = if swagger {
                match response.get("schema") {
                    Some(schema) => media_list(
                        media_types(operation, root, "produces"),
                        kind_of(Some(schema), 0),
                    ),
                    None => Vec::new(),
                }
            } else {
                contents_of(response)
            };
            Response {
                status,
                description: text_at(response, "description"),
                contents,
            }
        })
        .collect();
    Operation {
        method,
        path: path.to_string(),
        summary: text_at(operation, "summary"),
        description: text_at(operation, "description"),
        id: text_at(operation, "operationId"),
        deprecated: flag(operation, "deprecated"),
        parameters,
        body,
        responses,
    }
}

/// What a body or a response of OpenAPI 3 holds, by media type.
fn contents_of(part: &Value) -> Vec<Media> {
    entries(part.get("content"))
        .into_iter()
        .map(|(media_type, media)| Media {
            media_type,
            kind: kind_of(media.get("schema"), 0),
        })
        .collect()
}

/// The media types a Swagger 2 operation consumes or produces: its own,
/// or else the document's.
fn media_types(operation: &Value, root: &Value, key: &str) -> Vec<String> {
    let own: Vec<String> = list(operation.get(key)).iter().filter_map(scalar).collect();
    if !own.is_empty() {
        return own;
    }
    list(root.get(key)).iter().filter_map(scalar).collect()
}

fn media_list(types: Vec<String>, kind: String) -> Vec<Media> {
    if types.is_empty() {
        return vec![Media {
            media_type: String::new(),
            kind,
        }];
    }
    types
        .into_iter()
        .map(|media_type| Media {
            media_type,
            kind: kind.clone(),
        })
        .collect()
}

fn schema_of(root: &Value, name: String, schema: &Value) -> Schema {
    let schema = follow(root, schema);
    let mut properties = Vec::new();
    let mut required: Vec<String> = Vec::new();
    // The parts of an `allOf` that are written out give their properties
    // too; the ones that are references are named in the kind.
    let mut parts = vec![schema];
    parts.extend(
        list(schema.get("allOf"))
            .iter()
            .filter(|part| part.get("$ref").is_none()),
    );
    for part in parts {
        required.extend(list(part.get("required")).iter().filter_map(scalar));
        for (name, property) in entries(part.get("properties")) {
            properties.push(Property {
                name,
                kind: kind_of(Some(property), 0),
                required: false,
                description: text_at(property, "description"),
            });
        }
    }
    for property in &mut properties {
        property.required = required.contains(&property.name);
    }
    Schema {
        name,
        kind: kind_of(Some(schema), 0),
        description: text_at(schema, "description"),
        properties,
    }
}

/// A schema's type, in words.
fn kind_of(schema: Option<&Value>, depth: usize) -> String {
    let Some(schema) = schema else {
        return "any".to_string();
    };
    if depth > MOST_DEPTH {
        return "…".to_string();
    }
    if let Some(reference) = text_at(schema, "$ref") {
        return ref_name(&reference);
    }
    for (key, joint) in [("oneOf", " | "), ("anyOf", " | "), ("allOf", " & ")] {
        let parts = list(schema.get(key));
        if !parts.is_empty() {
            let kinds: Vec<String> = parts
                .iter()
                .map(|part| kind_of(Some(part), depth + 1))
                .collect();
            return kinds.join(joint);
        }
    }
    let types: Vec<String> = match schema.get("type") {
        Some(Value::Sequence(types)) => types.iter().filter_map(scalar).collect(),
        Some(kind) => scalar(kind).into_iter().collect(),
        None => Vec::new(),
    };
    let kinds: Vec<String> = types
        .iter()
        .map(|kind| match kind.as_str() {
            "array" => {
                let items = kind_of(schema.get("items"), depth + 1);
                if items.contains(' ') {
                    format!("array of {items}")
                } else {
                    format!("{items}[]")
                }
            }
            "object" => match schema.get("additionalProperties") {
                Some(Value::Bool(_)) | None => "object".to_string(),
                Some(values) => format!("map of {}", kind_of(Some(values), depth + 1)),
            },
            _ => match text_at(schema, "format") {
                Some(format) => format!("{kind} ({format})"),
                None => kind.clone(),
            },
        })
        .collect();
    let mut kind = match kinds.len() {
        0 if schema.get("properties").is_some() => "object".to_string(),
        0 if schema.get("items").is_some() => {
            format!("{}[]", kind_of(schema.get("items"), depth + 1))
        }
        0 => "any".to_string(),
        _ => kinds.join(" | "),
    };
    let values: Vec<String> = list(schema.get("enum")).iter().filter_map(scalar).collect();
    if !values.is_empty() {
        let mut shown: Vec<String> = values.iter().take(6).cloned().collect();
        if values.len() > shown.len() {
            shown.push("…".to_string());
        }
        kind = format!("{kind}: {}", shown.join(" | "));
    }
    kind
}

/// The name a reference ends in: "#/components/schemas/Pet" is "Pet".
fn ref_name(reference: &str) -> String {
    let last = reference.rsplit('/').next().unwrap_or(reference);
    unescape(last)
}

/// A part of a JSON pointer as the name it stands for.
fn unescape(part: &str) -> String {
    part.replace("~1", "/").replace("~0", "~")
}

/// `value`, or what it refers to when it is only a `$ref` inside the
/// document. One that leads nowhere, or round, stays as it is.
fn follow<'a>(root: &'a Value, mut value: &'a Value) -> &'a Value {
    for _ in 0..MOST_REFS {
        let Some(reference) = value.get("$ref").and_then(Value::as_str) else {
            return value;
        };
        let Some(pointer) = reference.strip_prefix("#/") else {
            return value;
        };
        let mut target = root;
        for part in pointer.split('/') {
            match target.get(unescape(part).as_str()) {
                Some(next) => target = next,
                None => return value,
            }
        }
        value = target;
    }
    value
}

/// A scalar as text: a string, or a number or a flag written as one.
fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Tagged(tagged) => scalar(&tagged.value),
        _ => None,
    }
}

fn text_at(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(scalar)
}

fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn list(value: Option<&Value>) -> &[Value] {
    match value {
        Some(Value::Sequence(items)) => items,
        _ => &[],
    }
}

/// The keys and values of a map, in the order they are written. A key
/// that is a number (`200:` in YAML) is taken as its text.
fn entries(value: Option<&Value>) -> Vec<(String, &Value)> {
    match value {
        Some(Value::Mapping(map)) => map
            .iter()
            .filter_map(|(key, value)| Some((scalar(key)?, value)))
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests;
