//! A trusted Root selects one finite, exact, read-only HTTP route independently
//! of authored request bytes. The wire restriction is repeated in the child.
use conduit_core::{
    AuthorityGrant, BaseCapabilityScope, BaseInstanceId, CapabilityEnvelopeId, OfferGeneration,
    ResourceGenerationId,
};
use conduit_web::{HttpMethod, HttpRequest, HttpScheme};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::path::PathBuf;

/// Independently selected by the trusted Host owner, not parsed from Source,
/// a request, a Plan or the provider response. This is an input to the local
/// disposable provider API, not a user/Body authority issuance service.
pub struct ReadOnlyHttpSelection {
    pub(super) grant: AuthorityGrant,
    pub(super) route: ReadOnlyHttpRoute,
    expected_endpoint: SocketAddr,
    expected_executable: PathBuf,
    base_instance_id: BaseInstanceId,
    provider_generation: u64,
    resource_generation_id: ResourceGenerationId,
}

impl ReadOnlyHttpSelection {
    pub fn new(
        grant: AuthorityGrant,
        offer_generation: OfferGeneration,
        provider: &super::IsolatedHttpBaseConfig,
        exact_path: &str,
    ) -> Result<Self, String> {
        let route = ReadOnlyHttpRoute {
            offer_generation,
            exact_path: exact_path.into(),
        };
        provider.validate()?;
        if provider.base_instance_id.as_str().is_empty()
            || provider.resource_generation_id.0.is_empty()
        {
            return Err("read-only HTTP selection lacks exact provider/resource identity".into());
        }
        route.validate_endpoint(&provider.authority, provider.endpoint)?;
        Ok(Self {
            grant,
            route,
            expected_endpoint: provider.endpoint,
            expected_executable: provider.executable.clone(),
            base_instance_id: provider.base_instance_id.clone(),
            provider_generation: provider.provider_generation,
            resource_generation_id: provider.resource_generation_id.clone(),
        })
    }

    pub(super) fn validate_provider(
        &self,
        provider: &super::IsolatedHttpBaseConfig,
    ) -> Result<(), String> {
        self.route
            .validate_endpoint(&provider.authority, provider.endpoint)?;
        if self.expected_endpoint != provider.endpoint
            || self.expected_executable != provider.executable
            || self.base_instance_id != provider.base_instance_id
            || self.provider_generation != provider.provider_generation
            || self.resource_generation_id != provider.resource_generation_id
        {
            return Err(
                "read-only HTTP selection is for a different endpoint or provider generation"
                    .into(),
            );
        }
        Ok(())
    }
}

/// Wire descriptor for a selected GET. It is descriptive, not authority:
/// the owner's grant, connected descriptor and opaque one-operation Base
/// possession remain required. Query, escaped path, body and all caller
/// headers are deliberately unsupported by this initial bounded profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadOnlyHttpRoute {
    pub(super) offer_generation: OfferGeneration,
    pub(super) exact_path: String,
}

impl ReadOnlyHttpRoute {
    pub(super) fn validate(&self) -> Result<(), String> {
        let path = self.exact_path.as_str();
        if self.offer_generation.0 == 0
            || path.len() > conduit_web::HTTP_MAXIMUM_TARGET_BYTES
            || !path.starts_with('/')
            || path.contains("//")
            || path.split('/').any(|part| matches!(part, "." | ".."))
            || !path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
        {
            return Err(
                "read-only HTTP selection requires one exact unescaped absolute path".into(),
            );
        }
        Ok(())
    }

    pub(super) fn validate_endpoint(
        &self,
        authority: &str,
        endpoint: SocketAddr,
    ) -> Result<(), String> {
        self.validate()?;
        // No DNS, no alternative Host header, no endpoint-string injection.
        if authority != endpoint.to_string() {
            return Err("read-only HTTP selection requires its literal socket authority".into());
        }
        Ok(())
    }

    pub(super) fn validate_request(
        &self,
        authority: &str,
        request: &HttpRequest,
    ) -> Result<(), String> {
        request
            .validate()
            .map_err(|_| "read-only HTTP request exceeds semantic bounds".to_string())?;
        if request.target.scheme() != &HttpScheme::Http
            || request.target.authority().as_str() != authority
            || request.target.path_and_query() != &self.exact_path
            || request.method != HttpMethod::Get
            || request.headers.iter().next().is_some()
            || !request.body.as_inline().is_some_and(|body| body.is_empty())
        {
            return Err(
                "read-only HTTP request differs from selected GET path or has headers/body".into(),
            );
        }
        Ok(())
    }

    /// Bind the route, literal socket authority and full issued scope without
    /// a digest self-reference. Both issuer and child independently recompute.
    /// This is scope identity, never a signature or a grant.
    pub(super) fn envelope(
        &self,
        scope: &BaseCapabilityScope,
        authority: &str,
        endpoint: SocketAddr,
    ) -> Result<CapabilityEnvelopeId, String> {
        self.validate_endpoint(authority, endpoint)?;
        let mut scope = scope.clone();
        scope.envelope_id = CapabilityEnvelopeId::from("http/read-only-envelope/preimage@1");
        let canonical = serde_json::to_vec(&(
            "conduit.http/read-only-selected@1",
            self,
            authority,
            endpoint,
            scope,
        ))
        .map_err(|_| "encode exact read-only HTTP scope".to_string())?;
        let digest = Sha256::digest(canonical);
        Ok(CapabilityEnvelopeId::from(format!(
            "http/read-only-selected@1/{digest:x}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_envelope_binds_every_scope_and_route_field() {
        let route = ReadOnlyHttpRoute {
            offer_generation: OfferGeneration(7),
            exact_path: "/capture".into(),
        };
        let endpoint = "127.0.0.1:43210".parse::<SocketAddr>().unwrap();
        let authority = endpoint.to_string();
        let scope = BaseCapabilityScope {
            host_id: "host/selected".into(),
            boot_id: "boot/selected".into(),
            base_instance_id: "base/selected".into(),
            base_provider_generation: 1,
            plan_id: "plan/selected".into(),
            active_play_id: "play/selected".into(),
            authority_grant_id: "grant/selected".into(),
            authority_contract_id: "authority/selected".into(),
            capability_id: "capability/selected".into(),
            implementation_id: "implementation/selected".into(),
            operation_contract_id: "operation/selected".into(),
            subject_kind: "kind/selected".into(),
            resource_pool_id: "pool/selected".into(),
            resource_generation_id: ResourceGenerationId("generation/selected".into()),
            envelope_id: "envelope/placeholder".into(),
            maximum_parameter_bytes: 1024,
            maximum_result_bytes: 1024,
            maximum_work_units: 1,
            maximum_in_flight: 1,
            maximum_operations: 1,
        };
        let sealed = route.envelope(&scope, &authority, endpoint).unwrap();
        let mut with_envelope = scope.clone();
        with_envelope.envelope_id = sealed.clone();
        assert_eq!(
            sealed,
            route
                .envelope(&with_envelope, &authority, endpoint)
                .unwrap()
        );

        let mut different = scope.clone();
        different.active_play_id = "play/other".into();
        assert_ne!(
            sealed,
            route.envelope(&different, &authority, endpoint).unwrap()
        );
        let mut different = scope.clone();
        different.boot_id = "boot/other".into();
        assert_ne!(
            sealed,
            route.envelope(&different, &authority, endpoint).unwrap()
        );
        let mut different = scope.clone();
        different.authority_grant_id = "grant/other".into();
        assert_ne!(
            sealed,
            route.envelope(&different, &authority, endpoint).unwrap()
        );
        let mut different = scope.clone();
        different.base_provider_generation += 1;
        assert_ne!(
            sealed,
            route.envelope(&different, &authority, endpoint).unwrap()
        );
        let mut different = scope.clone();
        different.resource_generation_id = ResourceGenerationId("resource/replacement".into());
        assert_ne!(
            sealed,
            route.envelope(&different, &authority, endpoint).unwrap()
        );
        let mut different_route = route.clone();
        different_route.offer_generation = OfferGeneration(8);
        assert_ne!(
            sealed,
            different_route
                .envelope(&scope, &authority, endpoint)
                .unwrap()
        );
        different_route = route.clone();
        different_route.exact_path = "/other".into();
        assert_ne!(
            sealed,
            different_route
                .envelope(&scope, &authority, endpoint)
                .unwrap()
        );
        let other = "127.0.0.1:43211".parse::<SocketAddr>().unwrap();
        assert!(route.envelope(&scope, &authority, other).is_err());
        assert_ne!(
            sealed,
            route.envelope(&scope, &other.to_string(), other).unwrap()
        );
    }
}
