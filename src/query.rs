//! Query parameters of list operations, from how the model says records can be sorted and filtered, named by
//! `sort_options()` and `filter_options()` of model-algebra-common:
//!
//! ```text
//! sort=lastName,-age,lastName.caseless,byName   sort keys in order; - sorts in descending order
//! lastName=Smith                 a field filter comparing with the value the client gives
//! age.gte=18                     the same, with an operator the client chooses: eq, ne, lt, lte, gt, gte
//! lastName.prefix=Sm             a named field filter, here a predicate with an argument
//! status.active=true             a filter the client only switches on: a fixed value, another field, or a
//!                                predicate without an argument
//! adults=true, nearby=5          named filters of the model
//! search=smi                     the title of the model (its title fields) contains the text, ignoring case
//! ```

use model_algebra_common::{
    Direction, FilterInput, FilterOption, FilterScope, Model, ValueType, filter_options,
    sort_options,
};
use serde_json::{Value, json};

use crate::Error;
use crate::schemas::{RefResolver, parameter_schema, type_schema};

/// What a definition works on: the field, or function(field, row).
fn subject(field: &str, function: Option<&str>) -> String {
    match function {
        Some(f) => format!("{f}({field}, row)"),
        None => field.to_string(),
    }
}

fn direction_name(direction: Direction) -> &'static str {
    match direction {
        Direction::Asc => "asc",
        Direction::Desc => "desc",
    }
}

/// The sort parameter, if records can be sorted.
pub fn sort_parameter(model: &Model) -> Result<Option<Value>, Error> {
    let options = sort_options(model)?;
    if options.is_empty() {
        return Ok(None);
    }
    let keys: Vec<String> = options
        .iter()
        .flat_map(|o| {
            o.directions.iter().map(|d| {
                if *d == Direction::Asc {
                    o.key.clone()
                } else {
                    format!("-{}", o.key)
                }
            })
        })
        .collect();
    let explained: Vec<String> = options
        .iter()
        .map(|option| {
            if let Some(sort_keys) = &option.sort_keys {
                let order: Vec<String> = sort_keys
                    .iter()
                    .map(|k| {
                        let what = match &k.field {
                            Some(field) => subject(field, k.function.as_deref()),
                            None => format!("{}(row)", k.function.as_deref().unwrap_or("")),
                        };
                        let desc = if k.direction == Some(Direction::Desc) {
                            " desc"
                        } else {
                            ""
                        };
                        format!("{what}{desc}")
                    })
                    .collect();
                return format!("{}: by {}", option.key, order.join(", "));
            }
            let only = if option.directions.len() == 1 {
                format!(", {} only", direction_name(option.directions[0]))
            } else {
                String::new()
            };
            let function = option
                .definition
                .as_ref()
                .and_then(|d| d.function.as_deref());
            format!(
                "{}: by {}{only}",
                option.key,
                subject(option.field.as_deref().unwrap_or(""), function)
            )
        })
        .collect();
    Ok(Some(json!({
        "name": "sort", "in": "query", "style": "form", "explode": false,
        "description": format!("Sort keys, applied in order; - sorts in descending order. {}.", explained.join("; ")),
        "schema": { "type": "array", "items": { "type": "string", "enum": keys } },
    })))
}

/// What the filter keeps, e.g. "age >= the value" or "isBlank(email, row) is true".
fn condition(option: &FilterOption) -> String {
    if let Some(fields) = &option.search {
        return format!(
            "{} contains the value, ignoring case (the search by title)",
            fields.join(" or ")
        );
    }
    if let Some(predicate) = &option.predicate {
        let mut args: Vec<&str> = Vec::new();
        if option.scope == FilterScope::Field {
            args.push(option.field.as_deref().unwrap_or(""));
        }
        args.push("row");
        if option.input == FilterInput::Value {
            args.push("value");
        }
        return format!("{predicate}({}) is true", args.join(", "));
    }
    let other = match (&option.other_field, option.input) {
        (Some(other), _) => other.clone(),
        (None, FilterInput::Value) => "the value".into(),
        (None, FilterInput::Switch) => option
            .value
            .as_ref()
            .map(Value::to_string)
            .unwrap_or_else(|| "undefined".into()),
    };
    let op = option.op.map(|o| o.symbol()).unwrap_or("=");
    format!(
        "{} {op} {other}",
        subject(
            option.field.as_deref().unwrap_or(""),
            option.function.as_deref()
        )
    )
}

fn filter_parameter(
    model: &Value,
    option: &FilterOption,
    resolve: &RefResolver,
) -> Result<Value, Error> {
    if option.input == FilterInput::Switch {
        return Ok(json!({
            "name": option.name, "in": "query",
            "description": format!("With true, only records where {}", condition(option)),
            "schema": { "type": "boolean" },
        }));
    }
    let schema = match &option.value_type {
        Some(ValueType::Type(t)) => type_schema(
            &serde_json::to_value(t)?,
            resolve,
            &format!("argument of filter {}", option.name),
        )?,
        _ => {
            let field = model["fields"]
                .as_array()
                .and_then(|fields| {
                    fields
                        .iter()
                        .find(|f| f["name"].as_str() == option.field.as_deref())
                })
                .cloned()
                .unwrap_or(Value::Null);
            parameter_schema(&field, resolve)?
        }
    };
    Ok(json!({
        "name": option.name, "in": "query",
        "description": format!("Only records where {}", condition(option)),
        "schema": schema,
    }))
}

/// Sort and filter parameters of the list operation of the model (`json` is the model as JSON).
pub fn query_parameters(
    model: &Model,
    json: &Value,
    resolve: &RefResolver,
) -> Result<Vec<Value>, Error> {
    let mut parameters: Vec<Value> = sort_parameter(model)?.into_iter().collect();
    for option in filter_options(model)? {
        parameters.push(filter_parameter(json, &option, resolve)?);
    }
    Ok(parameters)
}
