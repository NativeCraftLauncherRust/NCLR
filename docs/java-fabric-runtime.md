# Java Fabric runtime

## Scope

The Java runtime is a bounded, no-JIT Rust interpreter for imported client-side Fabric callbacks. It is independent of the iOS launcher and can be linked into the Horizon workspace as `hzr-java-runtime` and `hzr-fabric-runtime`.

The runtime supports the following operations.

- JVM class-file parsing with modified UTF-8, method handles, bootstrap records, exception tables and method descriptors.
- Verified instruction decoding with instruction-boundary checks for branches, switch tables, wide locals, invocation operands and exception ranges.
- A handle-based object heap with cycle-safe collection between callbacks, instruction, object, memory and call-depth budgets.
- Method dispatch, constructors, inheritance, fields, arrays, arithmetic, comparisons, exceptions, LambdaMetafactory and StringConcatFactory.
- A small standard-library surface for strings, boxing, collections, optional values, math, iterators and common Guava collection factories.
- Fabric entrypoint discovery, menu registration, extended menu codecs, payload registration and client receiver registration.
- ForgeConfigAPIPort-style configuration builders, bounded TOML application and registered config files.

The runtime deliberately exposes typed host bindings. Interpreted code cannot obtain a file descriptor, native pointer, arbitrary socket or unrestricted thread. Unsupported calls return a diagnostic with the Java method and callback trace.

## Imported package format

The generic Fabric converter stores class bytes and a lookup table under a private resource namespace.

```text
assets/<package-id>/nclr/fabric_runtime/entrypoints.json
assets/<package-id>/nclr/fabric_runtime/classes.json
assets/<package-id>/nclr/fabric_runtime/services.json
assets/<package-id>/nclr/fabric_runtime/classes/<sha256-of-class-path>.class
```

`classes.json` maps the original JVM binary name to the lower-case resource file name. This keeps resource paths portable while preserving case-sensitive Java class names. Class entries are bounded during import and are accepted by the package validator only below this exact namespace with the Java class magic.

The importer reads UTF-8 service declarations from the root JAR's `META-INF/services/` directory. It strips comments, drops duplicate names in declaration order and limits the number and size of descriptors. The service type and each provider must belong to the admitted class pool of this VM. Providers must be assignable, public and concrete, with a public no-argument constructor. `findFirst` and iterators instantiate providers on demand and cache them per loader. A reload clears the cache and invalidates existing iterators. Stream provider handles expose their type and construct instances on request. Guest class-loader handles have no filesystem or network access.

For an older import with a class index but no service index, the runtime can recover descriptors from an original JAR in the same profile's `originals/` folder with the recorded SHA-256. The executable class pool still comes exclusively from the imported class index. The launcher report distinguishes service declarations from runtime activation.

The converter continues to preserve ordinary `assets/` and `data/` resources through the existing path and content checks. It does not copy arbitrary JAR entries, scripts, native libraries or nested JARs into the runtime namespace.

Reimport the original JARs once after updating a resource-only or protocol-only installation. Those packages lack the class data needed to create menus and process input. The importer compares the original compressed members and preserves a backup when adding generated metadata to an otherwise identical package. The [launcher and loopback guide](../tools/fabric/README.md) covers the import sequence and controls.

## Client block behavior and item light

The 1.21.1 importer joins each registration site to its factory and constructor. The analyzer follows the intermediary method descriptors, captured constants, inherited implementations, state properties and shape operations. Different instances of one class can have different settings. The app builds a local vanilla baseline from the pinned resources and version adapter, then applies statically resolved or AI-assisted mod block layouts. Each import indexes declared Mixin classes and follows bounded builder calls, field aliases and configuration guards. The unmodified game provides the ABI symbol index. The local generator works without a state report. Previously enabled reports remain supported for comparison.

The review sheet groups evidence by block. A model may propose complete value orders with evidence references and disable a conditional addition when the analyzer explicitly exposes that option. The native verifier checks each axis before persisting a choice. The generation covers the profile, enabled packages and JSON configuration. A layout record also binds the evidence, prompt version, model and decision. The review sheet retries a rejected layout up to twice and records individual attempts. Network failures leave pending work in the checkpoint.

The connection validates the local catalog, binds each ordered state to its rendered model row and concatenates the runs in server registry order. The shape and light pass still runs on local bytecode. The server owns registry IDs and world updates.

The 1.21.1 importer joins each registration site to its factory and constructor. The analyzer follows the intermediary method descriptors, captured constants, inherited implementations, state properties and shape operations. Different instances of one class can have different settings. A local state report can supply the Java state order. When a Mixin, conditional registration or generated property changes block states, a bounded local [state declaration](fabric-state-declarations.md) (`nclr/state_declaration.json`) can patch the affected property domains instead of exporting the full report; only one report or one declaration may be enabled, and both are verified against the server at join time. On 26.3 the same declaration format (`protocol: 777`) patches both mod and vanilla block domains against the 26.3 `facts.json`, and the engine remaps the whole wire state table from zero onto the pinned 26.3 state IDs. The shape and light pass still runs on local bytecode. The server owns registry IDs and world updates.

For each state, the analyzer keeps separate outline, collision, face occlusion, support, interaction and emission values. It also recognizes explicit downward skylight and dampening overrides. The engine selects these values by property tuples after local default-state rotation. A property absent from the model can be removed from the local layout only when all its states have the same confirmed behavior, with the original wire stride preserved. The source model limit is 16,384 states per JAR. Expansion of a declared Java domain allows up to 65,536 local states per JAR, 4,096 per block, and remains subject to the engine's total state limit.

A proven empty shape stays empty. Missing occlusion leaves neighboring faces visible. Missing collision or outline uses a full cube. Unknown support and interaction add no support or auxiliary hit surface. Collision may also select one of two local shapes based on a cardinal neighbor being air or the same block. The normal shape applies without a world lookup. Arbitrary entity context, block entities, multiple independent neighbor tests and unsupported calls can leave channels unresolved. Mesh bounds alone do not establish collision.

A block item uses the emission of its Java default state. When that state is partly known, all possible completions must have the same known brightness. BlockItem constructors can bind a differently named block. Simple `assets/<namespace>/dynamiclights/item/*.json` entries can override the item using `match.items` (ID or array), `luminance` (0–15 or a `block_self` object) and optional `water_sensitive`. Conflicting declarations suppress the item value. Unknown values are omitted from tooltips, while confirmed zero is retained. Dynamic lighting follows the existing setting for players, mobs and dropped stacks. Placed block emission uses the state table independently.

The report lists first-pass coverage, missing channels, limits, recovered classes and unresolved item light. For a pure query, the local analyzer may explore up to two unknown guards. Only values identical on every explored path and consistent with all established facts can be offered for optional model review. A choice references a local candidate tied to the input generation and result digest. The model cannot provide geometry, brightness, bytecode, or registry order. Skipping a candidate preserves the first pass.

On a rebuild the analyzer can supplement an incomplete class index from a root JAR in the same profile's `originals/` directory with matching recorded SHA-256. The extra 8 MiB allowance is shared by all such imports. This recovery does not change executable classes or rewrite installed packages. A legacy package without sufficient metadata, bytecode or a matching original may require reimport. Changing the analyzer version invalidates older decisions. The derived resource cache includes the selected behavior keys and original file metadata. The world-generation snapshot separately versions its neighbor rules.

## How a session opens a menu

1. The client reads protocol declarations and dependency versions from the enabled packages. A library can satisfy a dependency without declaring its own network protocol. See the [protocol implementation notes](fabric-mod-protocol.md).
2. The client loads registered callbacks from local packages. During configuration it binds codecs to the server's registry IDs and applies matching server configuration data to a session copy. A reconnect starts with a fresh copy.
3. When Fabric sends an extended menu request, the client invokes the registered factory with the supplied initial data. The order of `addSlot` calls maps wire indices to player and storage slots. The first full content update must match this layout. A mismatch closes the menu before any items in that update are applied.
4. Slot actions use the ordinary multiplayer click path. Button clicks and key bindings invoke the registered callbacks. The server confirms inventory and equipment changes. The headless test viewport uses the same size and input helpers as the rendered window.
5. At resource mount time the model resolver follows local base references and compatible single-material geometry for custom models. It leaves the archive intact. The fallback represents the base appearance and cannot reproduce arbitrary effects, animated contents or every variant of a Java renderer.

## Translated record editors

A zero-slot form can open independently of the full Java screen when the local factory, data codec and screen agree on one record and its editable fields. The client traces the save callback to a registered outbound codec and checks the decoder against the constructor before adopting the encoder's field order. The current subset handles a UUID key, a bounded text field and an optional server-provided list of enum ordinals. A server error component disables editing. Composite actions and ambiguous bindings remain unavailable.

The game requires a matching window, a full zero-slot content update and a registered channel before sending. Only an explicit save sends the edited values. Model choices affect presentation only. The model never sees incoming records or typed text. These paths require separate device acceptance.

## Current verified scope

The regression suite includes the following checks.

- Rust unit tests for bytecode boundaries, object collection and runtime limits.
- A JDK differential test covering loops, switch tables, arrays, inheritance, records, LambdaMetafactory, string concatenation, arithmetic exceptions and index exceptions.
- Actual Traveler's Backpack 11.4.8 conversion. The package contains the runtime entrypoint descriptor, class index and hashed class files, and passes the full Horizon package validator.
- Actual Traveler's Backpack runtime registration replay. The bounded runtime discovers three extended menus, three client screens, six clientbound payloads, six receivers, six serverbound payloads and three ForgeConfigAPIPort config files.
- The live menu bridge. It performs the Fabric handshake, opens a server-selected menu, derives interleaved player and container slot mappings, applies server item-stack updates, routes screen buttons and key bindings, refreshes the custom screen after payloads, and clears state on disconnect.
- An isolated Fabric 26.3 server with Fabric API, Traveler's Backpack 11.4.8 and ForgeConfigAPIPort 26.3.1. The client imports the two mod JARs. Test inputs cover 27 and 36 storage slots, changes through item components and server configuration, survival placement, storage, equipment, touch key input and persistence after reconnect.
- An unrelated Java fixture returns two different layouts from one factory. The player slots are interleaved with storage slots. The test checks both wire mapping directions, draw commands, retrieval, a server-side item count and rejection of an undersized update after reopening.
- A JDK differential test for primitive lambda return adaptation. Boolean and integer method references are boxed according to LambdaMetafactory's instantiated method type, constructor handles return their created object, and void method references remain void.

## Deliberate boundary

The runtime connects to the live Horizon play session for a limited set of Fabric APIs. It does not load Mixin transformers, run arbitrary renderers or execute unrestricted Java. A state declaration is a local claim about injected state changes, not proof that every Mixin is covered. The screen bridge accepts validated draw commands and the resource bridge accepts validated models and textures. Server item and block state remain authoritative. Optional startup paths can still report unbound calls, including fluid transfer, recipe serializers and advancements. The tests above do not cover those features.

## Acceptance evidence

The loopback suite runs a headless Horizon game client against a real local Java server. It checks resolved sprites, geometry, draw commands, hit targets and server replies. These results do not verify GPU output or touch delivery on an iPhone. The launcher build separately checks the final binary symbols, runtime markers and IPA contents. For device acceptance, repeat the two-JAR flow in the launcher guide and verify the displayed textures, button placement, touch key and reconnect behavior on the phone.
