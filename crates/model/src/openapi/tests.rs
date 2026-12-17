use super::*;

const PETS: &str = r#"openapi: 3.0.3
info:
  title: Петстор 😀
  version: "1.0.0"
  description: |
    A sample **API**.
servers:
  - url: https://petstore.example.com/v1
    description: Production
tags:
  - name: pets
    description: Everything about pets
  - name: unused
paths:
  /pets/{petId}:
    parameters:
      - name: petId
        in: path
        required: true
        schema:
          type: string
          format: uuid
      - $ref: '#/components/parameters/Verbose'
    get:
      tags: [pets]
      summary: Info for a pet
      operationId: showPetById
      parameters:
        - name: verbose
          in: query
          description: Says more.
          schema:
            type: boolean
      responses:
        200:
          description: The pet
          content:
            application/json:
              schema:
                $ref: '#/components/schemas/Pet'
        default:
          $ref: '#/components/responses/Error'
    delete:
      deprecated: true
      responses:
        "204":
          description: Gone
  /pets:
    post:
      tags: [pets, admin]
      requestBody:
        required: true
        content:
          application/json:
            schema:
              $ref: '#/components/schemas/Pet'
      responses:
        "201":
          description: Made
components:
  parameters:
    Verbose:
      name: verbose
      in: query
      schema:
        type: integer
  responses:
    Error:
      description: Something went wrong
      content:
        application/json:
          schema:
            $ref: '#/components/schemas/Error'
  schemas:
    Pet:
      type: object
      required: [id, name]
      properties:
        name:
          type: string
        id:
          type: integer
          format: int64
        tags:
          type: array
          items:
            type: string
        owner:
          $ref: '#/components/schemas/Pet'
        status:
          type: string
          enum: [available, sold]
    Error:
      type: object
      properties:
        code:
          type: integer
"#;

fn pets() -> Spec {
    parse(PETS, Format::Yaml).unwrap().unwrap()
}

#[test]
fn the_head_of_a_spec() {
    let spec = pets();
    assert_eq!(spec.title, "Петстор 😀");
    assert_eq!(spec.version, "1.0.0");
    assert_eq!(spec.dialect, "OpenAPI 3.0.3");
    assert_eq!(spec.description.as_deref(), Some("A sample **API**.\n"));
    assert_eq!(
        spec.servers,
        [Server {
            url: "https://petstore.example.com/v1".to_string(),
            description: Some("Production".to_string()),
        }]
    );
}

#[test]
fn operations_are_grouped_by_tag_in_the_order_written() {
    let spec = pets();
    let groups: Vec<(&str, Vec<(Method, &str)>)> = spec
        .groups
        .iter()
        .map(|group| {
            let operations = group
                .operations
                .iter()
                .map(|operation| (operation.method, operation.path.as_str()))
                .collect();
            (group.name.as_str(), operations)
        })
        .collect();
    assert_eq!(
        groups,
        [
            (
                "pets",
                vec![(Method::Get, "/pets/{petId}"), (Method::Post, "/pets")]
            ),
            // Not listed at the top: after those that are. `unused` has
            // nothing, so it is not there.
            ("default", vec![(Method::Delete, "/pets/{petId}")]),
            ("admin", vec![(Method::Post, "/pets")]),
        ]
    );
    assert_eq!(
        spec.groups[0].description.as_deref(),
        Some("Everything about pets")
    );
    assert!(spec.groups[1].operations[0].deprecated);
}

#[test]
fn parameters_of_the_path_and_of_the_operation() {
    let spec = pets();
    let get = &spec.groups[0].operations[0];
    assert_eq!(get.id.as_deref(), Some("showPetById"));
    let parameters: Vec<(&str, &str, &str, bool)> = get
        .parameters
        .iter()
        .map(|parameter| {
            (
                parameter.name.as_str(),
                parameter.location.as_str(),
                parameter.kind.as_str(),
                parameter.required,
            )
        })
        .collect();
    // The operation's own `verbose` takes the place of the path's, which
    // came through a reference.
    assert_eq!(
        parameters,
        [
            ("petId", "path", "string (uuid)", true),
            ("verbose", "query", "boolean", false),
        ]
    );
    assert_eq!(get.parameters[1].description.as_deref(), Some("Says more."));
}

/// A response as its status, what it says and what it holds.
type Answer<'a> = (&'a str, Option<&'a str>, Vec<(&'a str, &'a str)>);

#[test]
fn responses_and_bodies() {
    let spec = pets();
    let get = &spec.groups[0].operations[0];
    let responses: Vec<Answer> = get
        .responses
        .iter()
        .map(|response| {
            (
                response.status.as_str(),
                response.description.as_deref(),
                response
                    .contents
                    .iter()
                    .map(|media| (media.media_type.as_str(), media.kind.as_str()))
                    .collect(),
            )
        })
        .collect();
    // `200:` unquoted is a number in YAML; a response by reference is
    // the one it refers to.
    assert_eq!(
        responses,
        [
            ("200", Some("The pet"), vec![("application/json", "Pet")]),
            (
                "default",
                Some("Something went wrong"),
                vec![("application/json", "Error")]
            ),
        ]
    );
    let post = &spec.groups[0].operations[1];
    let body = post.body.as_ref().unwrap();
    assert!(body.required);
    assert_eq!(body.contents[0].kind, "Pet");
}

#[test]
fn schemas_with_their_properties_in_order() {
    let spec = pets();
    let names: Vec<&str> = spec
        .schemas
        .iter()
        .map(|schema| schema.name.as_str())
        .collect();
    assert_eq!(names, ["Pet", "Error"]);
    let pet: Vec<(&str, &str, bool)> = spec.schemas[0]
        .properties
        .iter()
        .map(|property| {
            (
                property.name.as_str(),
                property.kind.as_str(),
                property.required,
            )
        })
        .collect();
    // A schema that refers to itself is named, not expanded.
    assert_eq!(
        pet,
        [
            ("name", "string", true),
            ("id", "integer (int64)", true),
            ("tags", "string[]", false),
            ("owner", "Pet", false),
            ("status", "string: available | sold", false),
        ]
    );
    assert_eq!(spec.schemas[0].kind, "object");
}

#[test]
fn json_keeps_the_order_written() {
    let text = r#"{
        "openapi": "3.1.0",
        "info": {"title": "T", "version": "2"},
        "paths": {
            "/z": {"get": {"responses": {"200": {"description": "ok"}}}},
            "/a": {"get": {"responses": {}}}
        },
        "components": {"schemas": {
            "Zebra": {"type": ["string", "null"]},
            "Apple": {"type": "object", "additionalProperties": {"type": "integer"}}
        }}
    }"#;
    let spec = parse(text, Format::Json).unwrap().unwrap();
    let paths: Vec<&str> = spec.groups[0]
        .operations
        .iter()
        .map(|operation| operation.path.as_str())
        .collect();
    assert_eq!(paths, ["/z", "/a"]);
    let schemas: Vec<(&str, &str)> = spec
        .schemas
        .iter()
        .map(|schema| (schema.name.as_str(), schema.kind.as_str()))
        .collect();
    assert_eq!(
        schemas,
        [("Zebra", "string | null"), ("Apple", "map of integer")]
    );
}

#[test]
fn swagger_two() {
    let text = r#"swagger: "2.0"
info: {title: Old, version: v1}
host: api.example.com
basePath: /v1
schemes: [https, http]
consumes: [application/json]
produces: [application/xml]
paths:
  /pets:
    post:
      parameters:
        - in: body
          name: pet
          required: true
          schema:
            $ref: '#/definitions/Pet'
        - in: query
          name: limit
          type: array
          items:
            type: integer
      responses:
        200:
          description: ok
          schema:
            type: array
            items:
              $ref: '#/definitions/Pet'
definitions:
  Pet:
    properties:
      name: {type: string}
"#;
    let spec = parse(text, Format::Yaml).unwrap().unwrap();
    assert_eq!(spec.dialect, "Swagger 2.0");
    let urls: Vec<&str> = spec
        .servers
        .iter()
        .map(|server| server.url.as_str())
        .collect();
    assert_eq!(
        urls,
        ["https://api.example.com/v1", "http://api.example.com/v1"]
    );
    let post = &spec.groups[0].operations[0];
    let body = post.body.as_ref().unwrap();
    assert_eq!(
        body.contents,
        [Media {
            media_type: "application/json".to_string(),
            kind: "Pet".to_string()
        }]
    );
    assert_eq!(post.parameters.len(), 1);
    assert_eq!(post.parameters[0].kind, "integer[]");
    assert_eq!(
        post.responses[0].contents,
        [Media {
            media_type: "application/xml".to_string(),
            kind: "Pet[]".to_string()
        }]
    );
    assert_eq!(spec.schemas[0].name, "Pet");
    assert_eq!(spec.schemas[0].kind, "object");
}

#[test]
fn references_that_go_round_end() {
    let text = r##"openapi: 3.0.0
info: {title: Loop, version: "1"}
paths:
  /a:
    get:
      parameters:
        - $ref: '#/components/parameters/A'
      responses:
        default:
          $ref: '#/components/responses/R'
components:
  parameters:
    A: {$ref: '#/components/parameters/B'}
    B: {$ref: '#/components/parameters/A'}
  responses:
    R: {$ref: '#/components/responses/R'}
"##;
    let spec = parse(text, Format::Yaml).unwrap().unwrap();
    let get = &spec.groups[0].operations[0];
    assert!(get.parameters.is_empty());
    assert_eq!(get.responses[0].description, None);
}

#[test]
fn what_is_no_spec() {
    assert_eq!(parse("name: x\nversion: 1\n", Format::Yaml), Ok(None));
    assert_eq!(parse("[1, 2]", Format::Json), Ok(None));
    assert_eq!(parse("", Format::Yaml), Ok(None));
    assert!(parse("{\"openapi\": ", Format::Json).is_err());
    assert!(parse("a: [1,\n", Format::Yaml).is_err());
    assert!(looks_like_spec("openapi: 3.0.0\n"));
    assert!(looks_like_spec("{\n  \"swagger\": \"2.0\"\n}"));
    assert!(!looks_like_spec("{\"name\": \"openapi\"}"));
    assert_eq!(Format::of(Path::new("a/B.YML")), Some(Format::Yaml));
    assert_eq!(Format::of(Path::new("a/b.json")), Some(Format::Json));
    assert_eq!(Format::of(Path::new("a/b.md")), None);
}

#[test]
fn every_start_of_a_spec_is_read() {
    // A spec is read again at every change while it is previewed: half
    // typed, cut in the middle of a letter's worth of bytes, never a
    // panic.
    for end in PETS
        .char_indices()
        .map(|(index, _)| index)
        .chain([PETS.len()])
    {
        let _ = parse(&PETS[..end], Format::Yaml);
    }
    let json = r##"{"openapi":"3.0.0","info":{"title":"Ж 😀","version":"1"},"paths":{"/a":{"get":{"responses":{"200":{"description":"да","content":{"a/b":{"schema":{"type":"array","items":{"$ref":"#/x/Я"}}}}}}}}}}"##;
    for end in json
        .char_indices()
        .map(|(index, _)| index)
        .chain([json.len()])
    {
        let _ = parse(&json[..end], Format::Json);
    }
}

#[test]
fn the_lines_of_the_parts_of_a_yaml_spec() {
    let lines = Lines::of(PETS, Format::Yaml);
    assert_eq!(lines.at(&["openapi"]), Some(0));
    assert_eq!(lines.at(&["info"]), Some(1));
    assert_eq!(lines.at(&["info", "description"]), Some(4));
    // In a sequence.
    assert_eq!(lines.at(&["tags", "-", "description"]), Some(11));
    assert_eq!(lines.at(&["paths"]), Some(13));
    assert_eq!(lines.at(&["paths", "/pets/{petId}"]), Some(14));
    assert_eq!(lines.at(&["paths", "/pets/{petId}", "get"]), Some(23));
    assert_eq!(lines.at(&["paths", "/pets/{petId}", "delete"]), Some(42));
    assert_eq!(lines.at(&["paths", "/pets", "post"]), Some(48));
    assert_eq!(lines.at(&["components", "schemas"]), Some(73));
    assert_eq!(lines.at(&["components", "schemas", "Pet"]), Some(74));
    assert_eq!(lines.at(&["components", "schemas", "Error"]), Some(92));
    // Deeper than kept.
    assert_eq!(lines.at(&["components", "schemas", "Pet", "type"]), None);
    assert_eq!(lines.at(&["paths", "/nothing", "get"]), None);
}

#[test]
fn yaml_keys_in_quotes_sequences_and_block_scalars() {
    let text = [
        "# A spec",
        "openapi: 3.0.0",
        "info:",
        "  description: |",
        "    get: not a key",
        "",
        "    paths: nor this",
        "  title: T # a comment: here",
        "'paths':",
        "  \"/a\\u0062\":",
        "    'get': {responses: {}}",
        "  /c:",
        "    put:",
        "      description: >-",
        "        folded: text",
        "    post: {}",
        "seq:",
        "- x: 1",
        "  z: 3",
        "- y: 2",
        "---",
        "definitions:",
        "  'It''s':",
        "    type: string",
    ]
    .join("\r\n");
    let lines = Lines::of(&text, Format::Yaml);
    assert_eq!(lines.at(&["openapi"]), Some(1));
    assert_eq!(lines.at(&["info", "get"]), None);
    assert_eq!(lines.at(&["info", "paths"]), None);
    assert_eq!(lines.at(&["info", "title"]), Some(7));
    assert_eq!(lines.at(&["paths"]), Some(8));
    assert_eq!(lines.at(&["paths", "/ab", "get"]), Some(10));
    assert_eq!(lines.at(&["paths", "/c", "put"]), Some(12));
    assert_eq!(lines.at(&["paths", "/c", "put", "folded"]), None);
    assert_eq!(lines.at(&["paths", "/c", "post"]), Some(15));
    assert_eq!(lines.at(&["seq", "-", "x"]), Some(17));
    assert_eq!(lines.at(&["seq", "-", "z"]), Some(18));
    assert_eq!(lines.at(&["seq", "-", "y"]), Some(19));
    // A document of its own.
    assert_eq!(lines.at(&["definitions", "It's"]), Some(22));
}

#[test]
fn the_lines_of_the_parts_of_a_json_spec() {
    let text = "{\n  \"openapi\": \"3.1.0\",\n  \"info\": {\"title\": \"a \\\"{\\\" b\", \"version\": \"2\"},\n  \"paths\": {\n    \"\\/z\": {\n      \"get\": {\"responses\": {\"200\": {\"description\": \"ok\"}}},\n      \"post\": {}\n    },\n    \"/a\": {\"get\": {\"tags\": [\"x\", {\"y\": 1}]}}\n  },\n  \"components\": {\"schemas\": {\n    \"Zebra\": {\"type\": [\"string\", \"null\"]}\n  }}\n}";
    let lines = Lines::of(text, Format::Json);
    assert_eq!(lines.at(&["openapi"]), Some(1));
    assert_eq!(lines.at(&["info"]), Some(2));
    assert_eq!(lines.at(&["info", "version"]), Some(2));
    assert_eq!(lines.at(&["paths"]), Some(3));
    assert_eq!(lines.at(&["paths", "/z"]), Some(4));
    assert_eq!(lines.at(&["paths", "/z", "get"]), Some(5));
    assert_eq!(lines.at(&["paths", "/z", "post"]), Some(6));
    assert_eq!(lines.at(&["paths", "/a", "get"]), Some(8));
    // A value is no key.
    assert_eq!(lines.at(&["paths", "/a", "x"]), None);
    assert_eq!(lines.at(&["components", "schemas"]), Some(10));
    assert_eq!(lines.at(&["components", "schemas", "Zebra"]), Some(11));
}

#[test]
fn the_lines_of_every_start_of_a_spec_are_read() {
    for end in PETS
        .char_indices()
        .map(|(index, _)| index)
        .chain([PETS.len()])
    {
        let _ = Lines::of(&PETS[..end], Format::Yaml);
        let _ = Lines::of(&PETS[..end], Format::Json);
    }
    let json =
        r#"{"openapi":"3.0.0","info":{"title":"Ж 😀\"","version":"1"},"paths":{"/я":{"get":{}}}}"#;
    for end in json
        .char_indices()
        .map(|(index, _)| index)
        .chain([json.len()])
    {
        let _ = Lines::of(&json[..end], Format::Json);
        let _ = Lines::of(&json[..end], Format::Yaml);
    }
    assert_eq!(
        Lines::of(json, Format::Json).at(&["paths", "/я", "get"]),
        Some(0)
    );
}
