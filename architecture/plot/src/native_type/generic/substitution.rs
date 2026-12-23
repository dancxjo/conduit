//! Recursive substitution of finite native Type expressions.
use super::binding::Bindings;
use super::canonical::instantiated_name;
use super::{error, Context, MAXIMUM_GENERIC_INSTANTIATION_DEPTH};
use crate::prelude::*;
use crate::{
    SpannedText, SyntaxCheckDiagnostic, TypeDefinitionSyntax, TypeExpressionSyntax,
    TypeFieldSyntax, TypeSyntax, TypeVariantCaseSyntax, TypeVariantPayloadSyntax,
};

impl Context<'_> {
    pub(super) fn definition(
        &mut self,
        definition: &TypeDefinitionSyntax,
        arguments: &Bindings,
    ) -> Result<TypeDefinitionSyntax, SyntaxCheckDiagnostic> {
        Ok(match definition {
            TypeDefinitionSyntax::Quantity(definition) => {
                TypeDefinitionSyntax::Quantity(definition.clone())
            }
            TypeDefinitionSyntax::Scalar(expression) => {
                TypeDefinitionSyntax::Scalar(self.expression(expression, arguments)?)
            }
            TypeDefinitionSyntax::Record(fields) => TypeDefinitionSyntax::Record(
                fields
                    .iter()
                    .map(|field| self.field(field, arguments))
                    .collect::<Result<_, _>>()?,
            ),
            TypeDefinitionSyntax::Variant(cases) => TypeDefinitionSyntax::Variant(
                cases
                    .iter()
                    .map(|case| {
                        Ok(TypeVariantCaseSyntax {
                            tag: case.tag.clone(),
                            payload: match &case.payload {
                                TypeVariantPayloadSyntax::Empty => TypeVariantPayloadSyntax::Empty,
                                TypeVariantPayloadSyntax::Type(value) => {
                                    TypeVariantPayloadSyntax::Type(
                                        self.expression(value, arguments)?,
                                    )
                                }
                                TypeVariantPayloadSyntax::Record(fields) => {
                                    TypeVariantPayloadSyntax::Record(
                                        fields
                                            .iter()
                                            .map(|field| self.field(field, arguments))
                                            .collect::<Result<_, _>>()?,
                                    )
                                }
                            },
                            span: case.span,
                        })
                    })
                    .collect::<Result<_, SyntaxCheckDiagnostic>>()?,
            ),
        })
    }

    fn field(
        &mut self,
        field: &TypeFieldSyntax,
        arguments: &Bindings,
    ) -> Result<TypeFieldSyntax, SyntaxCheckDiagnostic> {
        Ok(TypeFieldSyntax {
            name: field.name.clone(),
            value_type: self.expression(&field.value_type, arguments)?,
            span: field.span,
        })
    }

    pub(super) fn expression(
        &mut self,
        expression: &TypeExpressionSyntax,
        substitutions: &Bindings,
    ) -> Result<TypeExpressionSyntax, SyntaxCheckDiagnostic> {
        self.expression_steps += 1;
        if self.expression_steps > 4096 {
            return Err(error(
                super::binding::type_span(expression),
                "native Type specialization exceeds its expression budget".into(),
            ));
        }
        match expression {
            TypeExpressionSyntax::Reference {
                value_type,
                arguments,
                maximum_bytes,
                refinements,
                span,
            } => {
                if arguments.is_empty() {
                    if let Some(substitution) = substitutions.types.get(&value_type.text) {
                        if maximum_bytes.is_some() || !refinements.is_empty() {
                            return Err(error(
                                *span,
                                "a generic Type parameter cannot be directly refined".into(),
                            ));
                        }
                        return Ok(substitution.clone());
                    }
                    if self.generics.contains_key(value_type.text.as_str()) {
                        return Err(error(
                            *span,
                            alloc::format!(
                                "generic semantic Type '{}' requires arguments",
                                value_type.text
                            ),
                        ));
                    }
                    return Ok(TypeExpressionSyntax::Reference {
                        value_type: value_type.clone(),
                        arguments: Vec::new(),
                        maximum_bytes: *maximum_bytes,
                        refinements: super::refinement::substitute(
                            refinements,
                            &substitutions.values,
                        )?,
                        span: *span,
                    });
                }
                if maximum_bytes.is_some() || !refinements.is_empty() {
                    return Err(error(
                        *span,
                        "a generic Type application cannot be directly refined".into(),
                    ));
                }
                let Some(template) = self.generics.get(value_type.text.as_str()).copied() else {
                    if self
                        .declarations
                        .iter()
                        .any(|candidate| candidate.name.text == value_type.text)
                    {
                        return Err(error(
                            *span,
                            alloc::format!(
                                "semantic Type '{}' does not accept generic arguments",
                                value_type.text
                            ),
                        ));
                    }
                    return Err(error(
                        *span,
                        alloc::format!(
                            "generic semantic Type '{}' is not in scope",
                            value_type.text
                        ),
                    ));
                };
                let (resolved, bindings) = self.bind(template, arguments, substitutions, *span)?;
                let origin = self.semantic_origin(template)?;
                let key = self.semantic_key(&origin, &resolved, &bindings);
                let cache_key = self.cache_key(template, &origin, &key, &bindings);
                if self.active.contains(&cache_key)
                    || self.active.len() >= MAXIMUM_GENERIC_INSTANTIATION_DEPTH
                {
                    return Err(error(
                        *span,
                        alloc::format!(
                            "recursive or unbounded generic semantic Type instantiation: {key}"
                        ),
                    ));
                }
                if let Some(alias) = self.checked_alias(template, &origin, &key, &cache_key)? {
                    return Ok(TypeExpressionSyntax::Reference {
                        value_type: alias,
                        arguments: Vec::new(),
                        maximum_bytes: None,
                        refinements: Vec::new(),
                        span: *span,
                    });
                }
                if !self.generated.contains_key(&cache_key) {
                    self.generated_instances += 1;
                    if self.generated_instances > 128 {
                        return Err(error(
                            *span,
                            "native Type specialization exceeds its generated-instance budget"
                                .into(),
                        ));
                    }
                    self.active.push(cache_key.clone());
                    let definition = self.definition(&template.definition, &bindings)?;
                    self.active.pop();
                    let generated_name = instantiated_name(&self.origin(template).name.text, &key);
                    let (generated_name, semantic_name) = if self
                        .generated
                        .values()
                        .any(|value| value.name.text == generated_name)
                    {
                        (
                            instantiated_name(&generated_name, &cache_key),
                            Some(generated_name),
                        )
                    } else {
                        (generated_name, None)
                    };
                    self.generated.insert(
                        cache_key.clone(),
                        TypeSyntax {
                            name: SpannedText {
                                text: generated_name,
                                span: template.name.span,
                            },
                            parameters: Vec::new(),
                            generic_context: Some(key.clone()),
                            semantic_name,
                            definition,
                            invariants: super::law::substitute(
                                &template.invariants,
                                &bindings.values,
                            )?,
                            span: template.span,
                        },
                    );
                }
                Ok(TypeExpressionSyntax::Reference {
                    value_type: SpannedText {
                        text: self.generated[&cache_key].name.text.clone(),
                        span: value_type.span,
                    },
                    arguments: Vec::new(),
                    maximum_bytes: None,
                    refinements: Vec::new(),
                    span: *span,
                })
            }
            TypeExpressionSyntax::Optional { value, span } => Ok(TypeExpressionSyntax::Optional {
                value: Box::new(self.expression(value, substitutions)?),
                span: *span,
            }),
            TypeExpressionSyntax::DataReference { value, span } => {
                Ok(TypeExpressionSyntax::DataReference {
                    value: Box::new(self.expression(value, substitutions)?),
                    span: *span,
                })
            }
            TypeExpressionSyntax::Collection {
                element,
                length,
                span,
            } => Ok(TypeExpressionSyntax::Collection {
                element: Box::new(self.expression(element, substitutions)?),
                length: Box::new(super::integer::extent(
                    length,
                    &substitutions.values,
                    false,
                )?),
                span: *span,
            }),
            TypeExpressionSyntax::Sequence {
                element,
                minimum_items,
                maximum_items,
                span,
            } => {
                let element = self.expression(element, substitutions)?;
                let minimum = super::integer::extent(minimum_items, &substitutions.values, true)?;
                let maximum = super::integer::extent(maximum_items, &substitutions.values, false)?;
                let minimum_count = minimum.literal_value().expect("normalized extent");
                let maximum_count = maximum.literal_value().expect("normalized extent");
                if minimum_count > maximum_count {
                    return Err(super::error(
                        maximum.span(),
                        alloc::format!(
                            "sequence maximum is {maximum_count} items; use at least {minimum_count} to admit its minimum"
                        ),
                    ));
                }
                Ok(TypeExpressionSyntax::Sequence {
                    element: Box::new(element),
                    minimum_items: Box::new(minimum),
                    maximum_items: Box::new(maximum),
                    span: *span,
                })
            }
        }
    }
}
