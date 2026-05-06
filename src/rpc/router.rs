//! Method-name registry for the JSON-RPC router.
//!
//! In Unit 1 the registry only enumerates names so callers can discover what
//! the server exposes (e.g., for a future `tools/list` aggregator). The actual
//! dispatch lives in `ecs::systems::rpc_dispatch_system`, which matches on the
//! method string and runs in the Bevy schedule with full world access.
//!
//! Future units (2+) extend this struct with tool/resource metadata and JSON
//! Schemas; the dispatch arm and the registry entry are added together so the
//! two stay in lockstep.

use bevy::ecs::resource::Resource;

/// Registered method metadata. Body is intentionally narrow at Unit 1; later
/// units bolt on `input_schema`, `output_schema`, descriptions, and capability
/// tags.
#[derive(Clone, Debug)]
pub struct MethodDef {
    pub name: &'static str,
    pub description: &'static str,
}

/// JSON-RPC method registry held as a Bevy resource. Read-only after startup.
#[derive(Debug, Default, Resource)]
pub struct JsonRpcRouter {
    methods: Vec<MethodDef>,
}

impl JsonRpcRouter {
    /// Builds the router with the Unit-1 baseline method set.
    pub fn new() -> Self {
        let mut router = Self::default();
        router.register(MethodDef {
            name: "initialize",
            description: "Negotiate protocol version and capabilities.",
        });
        router.register(MethodDef {
            name: "ping",
            description: "Liveness check; returns an empty object.",
        });
        router.register(MethodDef {
            name: "server.shutdown",
            description: "Request the server to exit gracefully.",
        });
        router.register(MethodDef {
            name: "resources/list",
            description: "List exposed paneru:// resources and templates.",
        });
        router.register(MethodDef {
            name: "resources/read",
            description: "Read the JSON contents of a paneru:// resource by URI.",
        });
        router.register(MethodDef {
            name: "tools/list",
            description: "List exposed tools with their JSON Schema input contracts.",
        });
        router.register(MethodDef {
            name: "tools/call",
            description: "Invoke a tool by name with structured arguments.",
        });
        router
    }

    pub fn register(&mut self, method: MethodDef) {
        self.methods.push(method);
    }

    pub fn methods(&self) -> &[MethodDef] {
        &self.methods
    }

    pub fn has_method(&self, name: &str) -> bool {
        self.methods.iter().any(|m| m.name == name)
    }
}
