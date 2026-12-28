//! The hand-written input `reference.rs` is generated from: how each function is reached, which function holds each
//! place and how many bytes the hooks copy or patch there, and the tick counters' reads. The generator (`generate`)
//! follows these routes in the reference build's exe, decodes each function there for its ranges and fields, and takes
//! each place's offset from the known table (`build::known`).
//!
//! For a new game build: add it to `build::known` with its places, point `REFERENCE` at it, and run
//! `cargo xtask reference <folder with the exes>`. Route offsets are the reference's, so a function the update changed
//! may need its offsets here re-read.

use crate::game::build::{
    ALERT_TEXT_SLOT, CHARACTER_GUI_BUILD_SLOT, CHARACTER_MENU_UPDATE_SLOT,
    EDIT_BOX_GET_CAPTION_SLOT, HUD_ALERT_TIMER_SLOT, HUD_BUILD_SLOT, MAIN_MENU_ROOT_FIND_SLOT,
    MAIN_MENU_UPDATE_SLOT, MOTOR_UPDATE_SLOT, NEXT_STATE_SLOT, OK_POPUP_SLOT, PLAY_STATE_GUI_SLOT,
    PLAY_STATE_LIFTED_SLOT, PLAY_STATE_START_SLOT, PLAY_STATE_UPDATE_SLOT, SET_MOTOR_VELOCITY_SLOT,
    TEXTBOX_SET_COLOUR_SLOT, TEXTBOX_SET_FONT_SLOT, TEXTBOX_SET_SHADOW_COLOUR_SLOT,
    TEXTBOX_SET_SHADOW_SLOT, TEXTBOX_SET_TEXT_ALIGN_SLOT, TEXTBOX_TEXT_REGION_SLOT,
    TEXTBOX_TEXT_SIZE_SLOT, TILE_EDITOR_LOAD_SLOT, WIDGET_PROPERTY_SLOT, WIDGET_SET_ENABLED_SLOT,
    WIDGET_SET_VISIBLE_SLOT, YES_NO_POPUP_SLOT,
};
use crate::game::bullet::convex::{MANIFOLDS_SLOT, PROCESS_SLOT};
use crate::game::bullet::islands::{
    ADD_MANIFOLDS_SLOT, MANIFOLD_BY_INDEX_SLOT, MANIFOLD_POINTER_SLOT, NEEDS_RESPONSE_SLOT,
    NUM_MANIFOLDS_SLOT,
};
use crate::game::bullet::row_solver::{ITERATION_SLOT, ITERATIONS_SLOT};

/// The build the table is generated from: its known places, and the exe of that build in `RETROFIT_GAME_EXES`.
pub const REFERENCE: &str = "1.1.0.915";

/// A function's route, naming earlier functions by their `ident`.
pub enum Hop {
    RttiSlot {
        class: &'static str,
        slot: u32,
    },
    SingleCallerOf {
        function: &'static str,
        call_at: u32,
    },
    CallIn {
        function: &'static str,
        offset: u32,
    },
    JumpIn {
        function: &'static str,
        offset: u32,
    },
    LeaIn {
        function: &'static str,
        offset: u32,
    },
    HeldSlot {
        function: &'static str,
        held_at: u32,
        slot: u32,
    },
    /// Found in the reference as the function holding this known place; elsewhere by its body alone.
    ByHash {
        seed: &'static str,
    },
}

pub struct SpecFunction {
    pub name: &'static str,
    pub ident: &'static str,
    pub hop: Hop,
}

/// A place: its Rust name, the function holding it, its name in the known table, and the bytes the hooks take.
pub struct SpecPlace {
    pub ident: &'static str,
    pub function: &'static str,
    pub known: &'static str,
    pub len: u32,
}

const DISPATCHER: &str = ".?AVParallelDispatcher@@";

pub static FUNCTIONS: [SpecFunction; 289] = [
    SpecFunction {
        name: "btDantzigSolver::solveMLCP",
        ident: "SOLVE_MLCP",
        hop: Hop::RttiSlot {
            class: ".?AVbtDantzigSolver@@",
            slot: 1,
        },
    },
    SpecFunction {
        name: "copyLowerToUpperTriangle",
        ident: "COPY_LOWER_TO_UPPER",
        hop: Hop::ByHash {
            seed: "copyLowerToUpperTriangle entry",
        },
    },
    SpecFunction {
        name: "createMLCPFast",
        ident: "CREATE_MLCP_FAST",
        hop: Hop::SingleCallerOf {
            function: "COPY_LOWER_TO_UPPER",
            call_at: 0x1aff,
        },
    },
    SpecFunction {
        name: "RotationalJoint::vf27",
        ident: "BEARING_MOTOR_UPDATE",
        hop: Hop::RttiSlot {
            class: ".?AVRotationalJoint@@",
            slot: MOTOR_UPDATE_SLOT,
        },
    },
    SpecFunction {
        name: "RotationalJoint::vf39",
        ident: "BEARING_SET_MOTOR_VELOCITY",
        hop: Hop::RttiSlot {
            class: ".?AVRotationalJoint@@",
            slot: SET_MOTOR_VELOCITY_SLOT,
        },
    },
    SpecFunction {
        name: "PistonJoint::vf27",
        ident: "PISTON_MOTOR_UPDATE",
        hop: Hop::RttiSlot {
            class: ".?AVPistonJoint@@",
            slot: 27,
        },
    },
    SpecFunction {
        name: "activate",
        ident: "ACTIVATE",
        hop: Hop::CallIn {
            function: "BEARING_MOTOR_UPDATE",
            offset: 0x19c,
        },
    },
    SpecFunction {
        name: "getHingeAngle",
        ident: "HINGE_ANGLE",
        hop: Hop::CallIn {
            function: "BEARING_MOTOR_UPDATE",
            offset: 0xb3,
        },
    },
    SpecFunction {
        name: "SequenceController::vf39",
        ident: "CONTROLLER_HOLD_LOOP",
        hop: Hop::RttiSlot {
            class: ".?AVSequenceController@@",
            slot: 39,
        },
    },
    SpecFunction {
        name: "SteeringController::vf39",
        ident: "STEERING_SET_MOTOR_VELOCITY",
        hop: Hop::RttiSlot {
            class: ".?AVSteeringController@@",
            slot: 39,
        },
    },
    SpecFunction {
        name: "seat hold loop (SteeringController::vf39's tail)",
        ident: "SEAT_HOLD_LOOP",
        hop: Hop::JumpIn {
            function: "STEERING_SET_MOTOR_VELOCITY",
            offset: 0x16e,
        },
    },
    SpecFunction {
        name: "GameInstance::vf1",
        ident: "GAME_TICK",
        hop: Hop::RttiSlot {
            class: ".?AVGameInstance@@",
            slot: 1,
        },
    },
    SpecFunction {
        name: "addManifoldsToIslands",
        ident: "ADD_MANIFOLDS",
        hop: Hop::ByHash {
            seed: "addManifoldsToIslands",
        },
    },
    SpecFunction {
        name: "buildAndProcessIslands",
        ident: "BUILD_AND_PROCESS",
        hop: Hop::HeldSlot {
            function: "ADD_MANIFOLDS",
            held_at: ADD_MANIFOLDS_SLOT,
            slot: 9,
        },
    },
    SpecFunction {
        name: "getIsland",
        ident: "GET_ISLAND",
        hop: Hop::CallIn {
            function: "ADD_MANIFOLDS",
            offset: 0x110,
        },
    },
    SpecFunction {
        name: "btAlignedAllocInternal",
        ident: "ALIGNED_ALLOC",
        hop: Hop::CallIn {
            function: "ADD_MANIFOLDS",
            offset: 0x153,
        },
    },
    SpecFunction {
        name: "btAlignedFreeInternal",
        ident: "ALIGNED_FREE",
        hop: Hop::CallIn {
            function: "ADD_MANIFOLDS",
            offset: 0x1e3,
        },
    },
    SpecFunction {
        name: "ParallelDispatcher::needsResponse",
        ident: "NEEDS_RESPONSE",
        hop: Hop::RttiSlot {
            class: DISPATCHER,
            slot: NEEDS_RESPONSE_SLOT,
        },
    },
    SpecFunction {
        name: "ParallelDispatcher::getNumManifolds",
        ident: "NUM_MANIFOLDS",
        hop: Hop::RttiSlot {
            class: DISPATCHER,
            slot: NUM_MANIFOLDS_SLOT,
        },
    },
    SpecFunction {
        name: "ParallelDispatcher::getManifoldByIndexInternal",
        ident: "MANIFOLD_BY_INDEX",
        hop: Hop::RttiSlot {
            class: DISPATCHER,
            slot: MANIFOLD_BY_INDEX_SLOT,
        },
    },
    SpecFunction {
        name: "ParallelDispatcher::getInternalManifoldPointer",
        ident: "MANIFOLD_POINTER",
        hop: Hop::RttiSlot {
            class: DISPATCHER,
            slot: MANIFOLD_POINTER_SLOT,
        },
    },
    SpecFunction {
        name: "tree-pair traversal's caller",
        ident: "TREE_TRAVERSAL_CALLER",
        hop: Hop::ByHash {
            seed: "tree-pair traversal call",
        },
    },
    SpecFunction {
        name: "tree-pair traversal",
        ident: "TREE_TRAVERSAL",
        hop: Hop::CallIn {
            function: "TREE_TRAVERSAL_CALLER",
            offset: 0x6b6,
        },
    },
    SpecFunction {
        name: "tree-pair leaf callback",
        ident: "TREE_LEAF",
        hop: Hop::CallIn {
            function: "TREE_TRAVERSAL",
            offset: 0x55d,
        },
    },
    SpecFunction {
        name: "PhysicsBase's init (it stores Bullet's contact-added callback)",
        ident: "PHYSICS_INIT",
        hop: Hop::ByHash {
            seed: "contact-added store",
        },
    },
    SpecFunction {
        name: "PhysicsBase's init's caller",
        ident: "PHYSICS_INIT_CALLER",
        hop: Hop::SingleCallerOf {
            function: "PHYSICS_INIT",
            call_at: 0x1f7,
        },
    },
    SpecFunction {
        name: "the contact-added callback (the game's material lookup)",
        ident: "CONTACT_ADDED",
        hop: Hop::LeaIn {
            function: "PHYSICS_INIT",
            offset: 0x226,
        },
    },
    SpecFunction {
        name: "btConvexConvexAlgorithm::processCollision",
        ident: "CONVEX_PROCESS",
        hop: Hop::ByHash {
            seed: "convex-convex processCollision",
        },
    },
    SpecFunction {
        name: "btConvexConvexAlgorithm::getAllContactManifolds",
        ident: "CONVEX_MANIFOLDS",
        hop: Hop::HeldSlot {
            function: "CONVEX_PROCESS",
            held_at: PROCESS_SLOT,
            slot: MANIFOLDS_SLOT,
        },
    },
    SpecFunction {
        name: "the contact-processed callback",
        ident: "CONTACT_PROCESSED",
        hop: Hop::ByHash {
            seed: "contact-processed callback",
        },
    },
    SpecFunction {
        name: "WaterAreaTriggerProxy::vf0 (its physics type)",
        ident: "WATER_TRIGGER_TYPE",
        hop: Hop::RttiSlot {
            class: ".?AVWaterAreaTriggerProxy@@",
            slot: 0,
        },
    },
    SpecFunction {
        name: "the body lookup by id",
        ident: "BODY_LOOKUP",
        hop: Hop::ByHash {
            seed: "body lookup by id",
        },
    },
    SpecFunction {
        name: "the turn of the world's impulse queues",
        ident: "IMPULSE_TURN",
        hop: Hop::ByHash {
            seed: "impulse queue turn",
        },
    },
    SpecFunction {
        name: "the update that turns every world's impulse queues",
        ident: "IMPULSE_TURN_CALLER",
        hop: Hop::SingleCallerOf {
            function: "IMPULSE_TURN",
            call_at: 0xcb,
        },
    },
    SpecFunction {
        name: "the impulse deque's move",
        ident: "IMPULSE_MOVE",
        hop: Hop::CallIn {
            function: "IMPULSE_TURN",
            offset: 0x99,
        },
    },
    SpecFunction {
        name: "the impulse deque's clearing",
        ident: "IMPULSE_CLEAR",
        hop: Hop::CallIn {
            function: "IMPULSE_MOVE",
            offset: 0x15,
        },
    },
    SpecFunction {
        name: "btCompoundCollisionAlgorithm::processCollision",
        ident: "COMPOUND_PROCESS",
        hop: Hop::ByHash {
            seed: "compound walk call",
        },
    },
    SpecFunction {
        name: "the compound's walk over its children",
        ident: "COMPOUND_WALK",
        hop: Hop::CallIn {
            function: "COMPOUND_PROCESS",
            offset: 0x730,
        },
    },
    SpecFunction {
        name: "btCompoundLeafCallback::ProcessChildShape",
        ident: "COMPOUND_LEAF",
        hop: Hop::CallIn {
            function: "COMPOUND_WALK",
            offset: 0x41d,
        },
    },
    SpecFunction {
        name: "btCompoundShape::addChildShape",
        ident: "COMPOUND_ADD_CHILD",
        hop: Hop::ByHash {
            seed: "compound child add",
        },
    },
    SpecFunction {
        name: "btDbvt::insert",
        ident: "TREE_INSERT",
        hop: Hop::CallIn {
            function: "COMPOUND_ADD_CHILD",
            offset: 0xff,
        },
    },
    SpecFunction {
        name: "insertleaf (btDbvt)",
        ident: "TREE_INSERT_LEAF",
        hop: Hop::CallIn {
            function: "TREE_INSERT",
            offset: 0x78,
        },
    },
    SpecFunction {
        name: "a sensor's look",
        ident: "SENSOR_LOOK",
        hop: Hop::RttiSlot {
            class: ".?AVSensorController@@",
            slot: 38,
        },
    },
    SpecFunction {
        name: "a sensor's hit",
        ident: "SENSOR_HIT",
        hop: Hop::RttiSlot {
            class: ".?AVSensorIgnoreShapeConvexResultCallback@@",
            slot: 2,
        },
    },
    SpecFunction {
        name: "convexSweepTest (btCollisionWorld)",
        ident: "SENSOR_SWEEP",
        hop: Hop::CallIn {
            function: "SENSOR_LOOK",
            offset: 0x71e,
        },
    },
    SpecFunction {
        name: "btSingleSweepCallback::process",
        ident: "SWEEP_STEP",
        hop: Hop::ByHash {
            seed: "sensor sweep step",
        },
    },
    SpecFunction {
        name: "btDbvtBroadphase::createProxy",
        ident: "PROXY_CREATE",
        hop: Hop::RttiSlot {
            class: ".?AVbtDbvtBroadphase2@@",
            slot: 1,
        },
    },
    SpecFunction {
        name: "btCollisionObject::setCollisionShape",
        ident: "SHAPE_SET",
        hop: Hop::RttiSlot {
            class: ".?AVbtRigidBody@@",
            slot: 1,
        },
    },
    SpecFunction {
        name: "btRigidBody::btRigidBody",
        ident: "RIGID_MADE",
        hop: Hop::ByHash {
            seed: "rigid body made",
        },
    },
    SpecFunction {
        name: "btCollisionObject::btCollisionObject",
        ident: "OBJECT_MADE",
        hop: Hop::CallIn {
            function: "RIGID_MADE",
            offset: 0x15,
        },
    },
    SpecFunction {
        name: "getShapes (a body's, for scripts)",
        ident: "GET_SHAPES",
        hop: Hop::ByHash {
            seed: "script body argument call",
        },
    },
    SpecFunction {
        name: "a script function's body",
        ident: "BODY_ARGUMENT",
        hop: Hop::CallIn {
            function: "GET_SHAPES",
            offset: 0x66,
        },
    },
    SpecFunction {
        name: "liftable (a shape's, for scripts)",
        ident: "LIFTABLE",
        hop: Hop::ByHash {
            seed: "script shape liftable",
        },
    },
    SpecFunction {
        name: "a script function's shape",
        ident: "SHAPE_ARGUMENT",
        hop: Hop::CallIn {
            function: "LIFTABLE",
            offset: 0x55,
        },
    },
    SpecFunction {
        name: "a shape's flags",
        ident: "SHAPE_FLAGS",
        hop: Hop::CallIn {
            function: "LIFTABLE",
            offset: 0x65,
        },
    },
    SpecFunction {
        name: "a shape's body",
        ident: "SHAPE_BODY",
        hop: Hop::CallIn {
            function: "SHAPE_FLAGS",
            offset: 0x2c,
        },
    },
    SpecFunction {
        name: "a flag of a kind of part",
        ident: "KIND_FLAG",
        hop: Hop::CallIn {
            function: "SHAPE_FLAGS",
            offset: 0x15e,
        },
    },
    SpecFunction {
        name: "a body on the lift",
        ident: "PUT_ON_LIFT",
        hop: Hop::ByHash {
            seed: "lift place asked",
        },
    },
    SpecFunction {
        name: "whether the lift holds a creation",
        ident: "LIFT_PLACE",
        hop: Hop::ByHash { seed: "lift place" },
    },
    SpecFunction {
        name: "a creation's bodies",
        ident: "CREATION_BODIES",
        hop: Hop::CallIn {
            function: "LIFT_PLACE",
            offset: 0x5a,
        },
    },
    SpecFunction {
        name: "a shape's box, turned",
        ident: "BOX_TURNED",
        hop: Hop::CallIn {
            function: "LIFT_PLACE",
            offset: 0x19a,
        },
    },
    SpecFunction {
        name: "a set of bodies freed",
        ident: "BODIES_FREED",
        hop: Hop::CallIn {
            function: "LIFT_PLACE",
            offset: 0x26c,
        },
    },
    SpecFunction {
        name: "PenetrationAnyContactResultCallback::addSingleResult",
        ident: "ANY_CONTACT",
        hop: Hop::RttiSlot {
            class: ".?AVPenetrationAnyContactResultCallback@@",
            slot: 2,
        },
    },
    SpecFunction {
        name: "what visits the things a question whether something touches meets",
        ident: "CONTACT_VISIT",
        hop: Hop::ByHash {
            seed: "contact pair call",
        },
    },
    SpecFunction {
        name: "btCollisionWorld::contactPairTest",
        ident: "CONTACT_PAIR",
        hop: Hop::CallIn {
            function: "CONTACT_VISIT",
            offset: 0x3a,
        },
    },
    SpecFunction {
        name: "a shape put into the squares it meets",
        ident: "SHAPE_CELLS",
        hop: Hop::ByHash {
            seed: "cell add call",
        },
    },
    SpecFunction {
        name: "a shape put into one square",
        ident: "CELL_ADD",
        hop: Hop::CallIn {
            function: "SHAPE_CELLS",
            offset: 0x146,
        },
    },
    SpecFunction {
        name: "the hash of a square",
        ident: "CELL_HASH",
        hop: Hop::CallIn {
            function: "CELL_ADD",
            offset: 0x2c,
        },
    },
    SpecFunction {
        name: "the search for a square",
        ident: "CELL_FIND",
        hop: Hop::CallIn {
            function: "CELL_ADD",
            offset: 0x3b,
        },
    },
    SpecFunction {
        name: "a shape put at the end of a square's list",
        ident: "CELL_PUSH",
        hop: Hop::CallIn {
            function: "CELL_ADD",
            offset: 0x80,
        },
    },
    SpecFunction {
        name: "a square marked as changed",
        ident: "CELL_MARK",
        hop: Hop::CallIn {
            function: "CELL_ADD",
            offset: 0x91,
        },
    },
    SpecFunction {
        name: "ThrusterController::vf38",
        ident: "THRUSTER_STEP",
        hop: Hop::RttiSlot {
            class: ".?AVThrusterController@@",
            slot: 38,
        },
    },
    SpecFunction {
        name: "a ray through the world",
        ident: "PHYSICS_RAY",
        hop: Hop::CallIn {
            function: "THRUSTER_STEP",
            offset: 0xaa6,
        },
    },
    SpecFunction {
        name: "whether an effect plays",
        ident: "EFFECT_PLAYS",
        hop: Hop::CallIn {
            function: "THRUSTER_STEP",
            offset: 0x438,
        },
    },
    SpecFunction {
        name: "the lists of the parts in sight",
        ident: "PART_LISTS",
        hop: Hop::ByHash {
            seed: "texture mark lists call",
        },
    },
    SpecFunction {
        name: "the three tasks that make a list",
        ident: "LIST_TASKS",
        hop: Hop::CallIn {
            function: "PART_LISTS",
            offset: 0x191,
        },
    },
    SpecFunction {
        name: "a list's task",
        ident: "LIST_TASK",
        hop: Hop::LeaIn {
            function: "LIST_TASKS",
            offset: 0xca,
        },
    },
    SpecFunction {
        name: "a list of the parts in sight",
        ident: "LIST_PARTS",
        hop: Hop::CallIn {
            function: "LIST_TASK",
            offset: 0x29,
        },
    },
    SpecFunction {
        name: "the level of detail of a part",
        ident: "PART_LEVEL",
        hop: Hop::CallIn {
            function: "LIST_PARTS",
            offset: 0x144,
        },
    },
    SpecFunction {
        name: "a level of detail marked as used",
        ident: "LEVEL_MARK",
        hop: Hop::CallIn {
            function: "PART_LEVEL",
            offset: 0x116,
        },
    },
    SpecFunction {
        name: "a mesh marked as used",
        ident: "MESH_MARK",
        hop: Hop::CallIn {
            function: "LEVEL_MARK",
            offset: 0x3a,
        },
    },
    SpecFunction {
        name: "the walks over the controllers of each world",
        ident: "CONTROLLER_WALKS",
        hop: Hop::ByHash {
            seed: "light place first walk",
        },
    },
    SpecFunction {
        name: "the walk over the controllers of a world",
        ident: "CONTROLLER_WALK",
        hop: Hop::CallIn {
            function: "CONTROLLER_WALKS",
            offset: 0xa7,
        },
    },
    SpecFunction {
        name: "LightController::vf37",
        ident: "LAMP_STEP",
        hop: Hop::RttiSlot {
            class: ".?AVLightController@@",
            slot: 37,
        },
    },
    SpecFunction {
        name: "SpotLightController::vf37",
        ident: "HEADLIGHT_STEP",
        hop: Hop::RttiSlot {
            class: ".?AVSpotLightController@@",
            slot: 37,
        },
    },
    SpecFunction {
        name: "a part's body",
        ident: "PART_BODY",
        hop: Hop::CallIn {
            function: "LAMP_STEP",
            offset: 0x71,
        },
    },
    SpecFunction {
        name: "the place of a body",
        ident: "BODY_PLACE",
        hop: Hop::CallIn {
            function: "LAMP_STEP",
            offset: 0xde,
        },
    },
    SpecFunction {
        name: "the place of a part in its body",
        ident: "PART_IN_BODY",
        hop: Hop::CallIn {
            function: "LAMP_STEP",
            offset: 0xee,
        },
    },
    SpecFunction {
        name: "an effect told its point",
        ident: "EFFECT_POINT",
        hop: Hop::CallIn {
            function: "LAMP_STEP",
            offset: 0x431,
        },
    },
    SpecFunction {
        name: "an effect told its turn",
        ident: "EFFECT_TURN",
        hop: Hop::CallIn {
            function: "LAMP_STEP",
            offset: 0x45d,
        },
    },
    SpecFunction {
        name: "an effect's place read by what draws it",
        ident: "EFFECT_DRAWN",
        hop: Hop::ByHash {
            seed: "light place drawn",
        },
    },
    SpecFunction {
        name: "what the weld tool finds of a creation it points at",
        ident: "WELD_AIM",
        hop: Hop::ByHash {
            seed: "weld aim flags call",
        },
    },
    SpecFunction {
        name: "btCompoundCollisionAlgorithm::getAllContactManifolds",
        ident: "COMPOUND_MANIFOLDS",
        hop: Hop::HeldSlot {
            function: "COMPOUND_PROCESS",
            held_at: PROCESS_SLOT,
            slot: MANIFOLDS_SLOT,
        },
    },
    SpecFunction {
        name: "the look at what each trigger holds",
        ident: "TRIGGER_LOOK",
        hop: Hop::ByHash {
            seed: "trigger look",
        },
    },
    SpecFunction {
        name: "the cull of a view",
        ident: "CULL_VIEW",
        hop: Hop::ByHash {
            seed: "part cull tasks call",
        },
    },
    // Not found by its own hash: another class has a function for its tasks that differs from this one only in
    // addresses.
    SpecFunction {
        name: "the cull's three tasks",
        ident: "CULL_TASKS",
        hop: Hop::CallIn {
            function: "CULL_VIEW",
            offset: 0x59b,
        },
    },
    SpecFunction {
        name: "the cull of the wide groups (its task)",
        ident: "CULL_WIDE",
        hop: Hop::LeaIn {
            function: "CULL_TASKS",
            offset: 0x11c,
        },
    },
    SpecFunction {
        name: "the cull of the wide groups' parts",
        ident: "CULL_WIDE_PARTS",
        hop: Hop::JumpIn {
            function: "CULL_WIDE",
            offset: 0x4,
        },
    },
    SpecFunction {
        name: "the cull of the narrow groups (its task)",
        ident: "CULL_NARROW",
        hop: Hop::LeaIn {
            function: "CULL_TASKS",
            offset: 0x171,
        },
    },
    SpecFunction {
        name: "the cull of the narrow groups' parts",
        ident: "CULL_NARROW_PARTS",
        hop: Hop::JumpIn {
            function: "CULL_NARROW",
            offset: 0x4,
        },
    },
    SpecFunction {
        name: "AreaTriggerManager::vf1 (its tick)",
        ident: "WATER_TICK",
        hop: Hop::RttiSlot {
            class: ".?AVAreaTriggerManager@@",
            slot: 1,
        },
    },
    SpecFunction {
        name: "the loop over the parts in one water",
        ident: "WATER_LOOP",
        hop: Hop::CallIn {
            function: "WATER_TICK",
            offset: 0x111,
        },
    },
    SpecFunction {
        name: "where a body is",
        ident: "BODY_TRANSFORM",
        hop: Hop::CallIn {
            function: "WATER_LOOP",
            offset: 0x20c,
        },
    },
    SpecFunction {
        name: "where a part is in its body",
        ident: "PART_PLACE",
        hop: Hop::CallIn {
            function: "WATER_LOOP",
            offset: 0x21e,
        },
    },
    SpecFunction {
        name: "the rotation in a matrix",
        ident: "MATRIX_ROTATION",
        hop: Hop::CallIn {
            function: "WATER_LOOP",
            offset: 0x541,
        },
    },
    SpecFunction {
        name: "the water of a number",
        ident: "WATER_FIND",
        hop: Hop::CallIn {
            function: "WATER_LOOP",
            offset: 0x7d,
        },
    },
    SpecFunction {
        name: "a creation's body by its number",
        ident: "BODY_FIND",
        hop: Hop::CallIn {
            function: "WATER_LOOP",
            offset: 0x185,
        },
    },
    SpecFunction {
        name: "a creation's body in the physics by its number",
        ident: "RIGID_FIND",
        hop: Hop::CallIn {
            function: "WATER_LOOP",
            offset: 0x19c,
        },
    },
    SpecFunction {
        name: "the water's push on a box",
        ident: "WATER_FORCE",
        hop: Hop::CallIn {
            function: "WATER_LOOP",
            offset: 0x76d,
        },
    },
    SpecFunction {
        name: "the change of a part's flags",
        ident: "PART_FLAGS",
        hop: Hop::CallIn {
            function: "WATER_LOOP",
            offset: 0x7e2,
        },
    },
    SpecFunction {
        name: "a world by its number",
        ident: "WORLD_FIND",
        hop: Hop::CallIn {
            function: "WATER_LOOP",
            offset: 0x8a8,
        },
    },
    SpecFunction {
        name: "the push into an impulse queue",
        ident: "IMPULSE_PUSH",
        hop: Hop::CallIn {
            function: "WATER_LOOP",
            offset: 0x91a,
        },
    },
    SpecFunction {
        name: "btSequentialImpulseConstraintSolver's iterations",
        ident: "ROW_ITERATIONS",
        hop: Hop::ByHash {
            seed: "row iterations",
        },
    },
    SpecFunction {
        name: "one iteration over a solve's rows",
        ident: "ROW_ITERATION",
        hop: Hop::HeldSlot {
            function: "ROW_ITERATIONS",
            held_at: ITERATIONS_SLOT as u32,
            slot: ITERATION_SLOT as u32,
        },
    },
    SpecFunction {
        name: "the setup of a solve's rows",
        ident: "ROW_SETUP",
        hop: Hop::HeldSlot {
            function: "ROW_ITERATIONS",
            held_at: ITERATIONS_SLOT as u32,
            slot: 12,
        },
    },
    SpecFunction {
        name: "the choice of the row functions",
        ident: "ROW_FUNCTIONS",
        hop: Hop::CallIn {
            function: "ROW_SETUP",
            offset: 0x4e,
        },
    },
    SpecFunction {
        name: "the row function with two limits",
        ident: "ROW_BOTH_LIMITS",
        hop: Hop::LeaIn {
            function: "ROW_FUNCTIONS",
            offset: 0xff,
        },
    },
    SpecFunction {
        name: "the row function with a lower limit",
        ident: "ROW_LOWER_LIMIT",
        hop: Hop::LeaIn {
            function: "ROW_FUNCTIONS",
            offset: 0x10d,
        },
    },
    SpecFunction {
        name: "PhysicsBase::vf1 (the physics step)",
        ident: "PHYSICS_STEP",
        hop: Hop::RttiSlot {
            class: ".?AVPhysicsBase@@",
            slot: 1,
        },
    },
    SpecFunction {
        name: "PlayState::vf10",
        ident: "PLAY_STATE_UPDATE",
        hop: Hop::RttiSlot {
            class: ".?AVPlayState@@",
            slot: PLAY_STATE_UPDATE_SLOT,
        },
    },
    SpecFunction {
        name: "the game tick's physics hang check",
        ident: "HANG_CHECK",
        hop: Hop::CallIn {
            function: "PLAY_STATE_UPDATE",
            offset: 0x10,
        },
    },
    SpecFunction {
        name: "a world's tick (the hang check's call for each world)",
        ident: "WORLD_TICK",
        hop: Hop::CallIn {
            function: "HANG_CHECK",
            offset: 0x8b,
        },
    },
    SpecFunction {
        name: "GameplayOptionsMenu::vf1 (builds the Gameplay page)",
        ident: "GAMEPLAY_OPTIONS_BUILD",
        hop: Hop::RttiSlot {
            class: ".?AVGameplayOptionsMenu@@",
            slot: 1,
        },
    },
    SpecFunction {
        name: "the options page's row push",
        ident: "ROW_PUSH",
        hop: Hop::CallIn {
            function: "GAMEPLAY_OPTIONS_BUILD",
            offset: 0xfc8,
        },
    },
    SpecFunction {
        name: "the options page's stack add",
        ident: "STACK_ADD",
        hop: Hop::CallIn {
            function: "GAMEPLAY_OPTIONS_BUILD",
            offset: 0xfd7,
        },
    },
    SpecFunction {
        name: "the options page's row release",
        ident: "ROW_RELEASE",
        hop: Hop::CallIn {
            function: "GAMEPLAY_OPTIONS_BUILD",
            offset: 0x155,
        },
    },
    SpecFunction {
        name: "the game's allocator",
        ident: "GAME_ALLOC",
        hop: Hop::CallIn {
            function: "GAMEPLAY_OPTIONS_BUILD",
            offset: 0x1fb,
        },
    },
    SpecFunction {
        name: "the pause menu's maker (makes InGameMainMenu2 and its options)",
        ident: "PAUSE_MENU_MAKE",
        hop: Hop::ByHash {
            seed: "in-game options check",
        },
    },
    SpecFunction {
        name: "the pause menu's maker of its options (reads its in-game flag by pointer)",
        ident: "OPTIONS_MAKE",
        hop: Hop::CallIn {
            function: "PAUSE_MENU_MAKE",
            offset: 0xc0,
        },
    },
    SpecFunction {
        name: "MyGUI::Widget::setEnabled",
        ident: "WIDGET_SET_ENABLED",
        hop: Hop::RttiSlot {
            class: ".?AVButton@MyGUI@@",
            slot: WIDGET_SET_ENABLED_SLOT,
        },
    },
    SpecFunction {
        name: "DisplayOptionsMenu::vf1 (builds the Display page)",
        ident: "DISPLAY_OPTIONS_BUILD",
        hop: Hop::RttiSlot {
            class: ".?AVDisplayOptionsMenu@@",
            slot: 1,
        },
    },
    SpecFunction {
        name: "the options page's fit of its scroll bar",
        ident: "PAGE_FIT",
        hop: Hop::CallIn {
            function: "DISPLAY_OPTIONS_BUILD",
            offset: 0x145c,
        },
    },
    SpecFunction {
        name: "ControlOptionsMenu::vf1 (builds the Controls page)",
        ident: "CONTROL_OPTIONS_BUILD",
        hop: Hop::RttiSlot {
            class: ".?AVControlOptionsMenu@@",
            slot: 1,
        },
    },
    SpecFunction {
        name: "an On/Off row's factory",
        ident: "ON_OFF_FACTORY",
        hop: Hop::CallIn {
            function: "CONTROL_OPTIONS_BUILD",
            offset: 0x9d,
        },
    },
    SpecFunction {
        name: "the On/Off row's shared-pointer maker",
        ident: "ON_OFF_MAKER",
        hop: Hop::CallIn {
            function: "CONTROL_OPTIONS_BUILD",
            offset: 0xa9,
        },
    },
    SpecFunction {
        name: "OptionsItemOnOff's constructor",
        ident: "ON_OFF_CONSTRUCTOR",
        hop: Hop::CallIn {
            function: "ON_OFF_FACTORY",
            offset: 0x16f,
        },
    },
    SpecFunction {
        name: "OptionsItemOnOff::vf1 (refresh)",
        ident: "ON_OFF_REFRESH",
        hop: Hop::RttiSlot {
            class: ".?AVOptionsItemOnOff@@",
            slot: 1,
        },
    },
    SpecFunction {
        name: "OptionsItemOnOff's look setter (refresh's tail)",
        ident: "ON_OFF_SET_LOOK",
        hop: Hop::JumpIn {
            function: "ON_OFF_REFRESH",
            offset: 0xa0,
        },
    },
    SpecFunction {
        name: "the Gameplay page's Physics Quality selection (the stored level's item, by its tag)",
        ident: "PHYSICS_CAPTION_SELECTION",
        hop: Hop::CallIn {
            function: "GAMEPLAY_OPTIONS_BUILD",
            offset: 0xfb9,
        },
    },
    SpecFunction {
        name: "OptionsItemDropDown's caption select",
        ident: "DROPDOWN_CAPTION_SELECT",
        hop: Hop::CallIn {
            function: "PHYSICS_CAPTION_SELECTION",
            offset: 0x2f1,
        },
    },
    SpecFunction {
        name: "the Physics Quality row's factory (an OptionsItemDropDown's)",
        ident: "DROPDOWN_FACTORY",
        hop: Hop::CallIn {
            function: "GAMEPLAY_OPTIONS_BUILD",
            offset: 0x178,
        },
    },
    SpecFunction {
        name: "OptionsItemDropDown's constructor",
        ident: "DROPDOWN_CONSTRUCTOR",
        hop: Hop::CallIn {
            function: "DROPDOWN_FACTORY",
            offset: 0x1cb,
        },
    },
    SpecFunction {
        name: "the OptionsItemDropDown row's shared-pointer maker",
        ident: "DROPDOWN_MAKER",
        hop: Hop::CallIn {
            function: "GAMEPLAY_OPTIONS_BUILD",
            offset: 0x184,
        },
    },
    SpecFunction {
        name: "OptionsItemDropDown's addItem",
        ident: "DROPDOWN_ADD_ITEM",
        hop: Hop::CallIn {
            function: "GAMEPLAY_OPTIONS_BUILD",
            offset: 0x296,
        },
    },
    SpecFunction {
        name: "OptionsItemDropDown::vf0 (its virtual destructor)",
        ident: "DROPDOWN_DESTRUCTOR",
        hop: Hop::RttiSlot {
            class: ".?AVOptionsItemDropDown@@",
            slot: 0,
        },
    },
    SpecFunction {
        name: "MyGUI::Any::Holder<PhysicsQuality>::vf2 (its clone)",
        ident: "HOLDER_CLONE",
        hop: Hop::RttiSlot {
            class: ".?AV?$Holder@W4PhysicsQuality@@@Any@MyGUI@@",
            slot: 2,
        },
    },
    SpecFunction {
        name: "OptionsItemDropDown's selection handler (it calls the row's std::function with the item's value)",
        ident: "DROPDOWN_ON_SELECT",
        hop: Hop::LeaIn {
            function: "DROPDOWN_CONSTRUCTOR",
            offset: 0x3d5,
        },
    },
    SpecFunction {
        name: "MainMenuRootGui::vf8 (the main menu's update)",
        ident: "MAIN_MENU_UPDATE",
        hop: Hop::RttiSlot {
            class: ".?AVMainMenuRootGui@@",
            slot: MAIN_MENU_UPDATE_SLOT,
        },
    },
    SpecFunction {
        name: "PopUpManager::vf8 (the game's OK popup)",
        ident: "OK_POPUP",
        hop: Hop::RttiSlot {
            class: ".?AVPopUpManager@@",
            slot: OK_POPUP_SLOT,
        },
    },
    SpecFunction {
        name: "PopUpManager::vf9 (the game's YES/NO popup)",
        ident: "YES_NO_POPUP",
        hop: Hop::RttiSlot {
            class: ".?AVPopUpManager@@",
            slot: YES_NO_POPUP_SLOT,
        },
    },
    SpecFunction {
        name: "InGameGuiManager::vf17 (the HUD's alert line)",
        ident: "ALERT_TEXT",
        hop: Hop::RttiSlot {
            class: ".?AVInGameGuiManager@@",
            slot: ALERT_TEXT_SLOT,
        },
    },
    SpecFunction {
        name: "HudGui2::vf8 (the alert's timer)",
        ident: "HUD_ALERT_TIMER",
        hop: Hop::RttiSlot {
            class: ".?AVHudGui2@@",
            slot: HUD_ALERT_TIMER_SLOT,
        },
    },
    SpecFunction {
        name: "PlayState::vf18 (the state's start)",
        ident: "PLAY_STATE_START",
        hop: Hop::RttiSlot {
            class: ".?AVPlayState@@",
            slot: PLAY_STATE_START_SLOT,
        },
    },
    SpecFunction {
        name: "PlayState::vf13 (the loading screen lifted)",
        ident: "PLAY_STATE_LIFTED",
        hop: Hop::RttiSlot {
            class: ".?AVPlayState@@",
            slot: PLAY_STATE_LIFTED_SLOT,
        },
    },
    SpecFunction {
        name: "PlayState::vf8 (the GUI step)",
        ident: "PLAY_STATE_GUI",
        hop: Hop::RttiSlot {
            class: ".?AVPlayState@@",
            slot: PLAY_STATE_GUI_SLOT,
        },
    },
    SpecFunction {
        name: "the GUI's frame",
        ident: "GUI_FRAME",
        hop: Hop::CallIn {
            function: "PLAY_STATE_GUI",
            offset: 0x42,
        },
    },
    SpecFunction {
        name: "InGameGuiManager's update (the HUD's hidden flag)",
        ident: "GUI_MANAGER_UPDATE",
        hop: Hop::CallIn {
            function: "GUI_FRAME",
            offset: 0x17f,
        },
    },
    SpecFunction {
        name: "HudGui2::vf1 (builds the HUD)",
        ident: "HUD_BUILD",
        hop: Hop::RttiSlot {
            class: ".?AVHudGui2@@",
            slot: HUD_BUILD_SLOT,
        },
    },
    SpecFunction {
        name: "MyGUI::Widget::findWidget",
        ident: "WIDGET_FIND",
        hop: Hop::ByHash {
            seed: "widget find",
        },
    },
    SpecFunction {
        name: "MyGUI::Widget::createWidgetT",
        ident: "WIDGET_CREATE",
        hop: Hop::ByHash {
            seed: "widget create",
        },
    },
    SpecFunction {
        name: "MyGUI::Widget::baseCreateWidget (createWidgetT's call)",
        ident: "WIDGET_BASE_CREATE",
        hop: Hop::CallIn {
            function: "WIDGET_CREATE",
            offset: 0x67,
        },
    },
    SpecFunction {
        name: "MyGUI::TextBox::setCaptionWithReplacing",
        ident: "CAPTION_WITH_REPLACING",
        hop: Hop::ByHash {
            seed: "caption with replacing",
        },
    },
    SpecFunction {
        name: "MyGUI::Widget::setVisible",
        ident: "TEXTBOX_SET_VISIBLE",
        hop: Hop::RttiSlot {
            class: ".?AVTextBox@MyGUI@@",
            slot: WIDGET_SET_VISIBLE_SLOT,
        },
    },
    SpecFunction {
        name: "MyGUI::TextBox::setFontName",
        ident: "TEXTBOX_SET_FONT",
        hop: Hop::RttiSlot {
            class: ".?AVTextBox@MyGUI@@",
            slot: TEXTBOX_SET_FONT_SLOT,
        },
    },
    SpecFunction {
        name: "MyGUI::TextBox::setTextAlign",
        ident: "TEXTBOX_SET_TEXT_ALIGN",
        hop: Hop::RttiSlot {
            class: ".?AVTextBox@MyGUI@@",
            slot: TEXTBOX_SET_TEXT_ALIGN_SLOT,
        },
    },
    SpecFunction {
        name: "MyGUI::TextBox::setTextColour",
        ident: "TEXTBOX_SET_COLOUR",
        hop: Hop::RttiSlot {
            class: ".?AVTextBox@MyGUI@@",
            slot: TEXTBOX_SET_COLOUR_SLOT,
        },
    },
    SpecFunction {
        name: "MyGUI::TextBox::setTextShadowColour",
        ident: "TEXTBOX_SET_SHADOW_COLOUR",
        hop: Hop::RttiSlot {
            class: ".?AVTextBox@MyGUI@@",
            slot: TEXTBOX_SET_SHADOW_COLOUR_SLOT,
        },
    },
    SpecFunction {
        name: "MyGUI::TextBox::setTextShadow",
        ident: "TEXTBOX_SET_SHADOW",
        hop: Hop::RttiSlot {
            class: ".?AVTextBox@MyGUI@@",
            slot: TEXTBOX_SET_SHADOW_SLOT,
        },
    },
    SpecFunction {
        name: "MyGUI::Widget::setPropertyOverride",
        ident: "WIDGET_PROPERTY",
        hop: Hop::RttiSlot {
            class: ".?AVWidget@MyGUI@@",
            slot: WIDGET_PROPERTY_SLOT,
        },
    },
    SpecFunction {
        name: "MyGUI::WidgetInput::setNeedKeyFocus",
        ident: "WIDGET_KEY_FOCUS",
        hop: Hop::CallIn {
            function: "WIDGET_PROPERTY",
            offset: 0x74f,
        },
    },
    SpecFunction {
        name: "MyGUI::WidgetInput::setNeedMouseFocus",
        ident: "WIDGET_MOUSE_FOCUS",
        hop: Hop::CallIn {
            function: "WIDGET_PROPERTY",
            offset: 0x78d,
        },
    },
    SpecFunction {
        name: "MyGUI::Widget::setColour",
        ident: "WIDGET_SET_COLOUR",
        hop: Hop::CallIn {
            function: "WIDGET_PROPERTY",
            offset: 0x660,
        },
    },
    SpecFunction {
        name: "MyGUI::Widget::setAlpha",
        ident: "WIDGET_SET_ALPHA",
        hop: Hop::CallIn {
            function: "WIDGET_PROPERTY",
            offset: 0x54c,
        },
    },
    SpecFunction {
        name: "MyGUI::Widget::setCoord(int, int, int, int)",
        ident: "WIDGET_SET_COORD",
        hop: Hop::ByHash {
            seed: "widget set coord",
        },
    },
    SpecFunction {
        name: "MyGUI::TextBox::getTextSize",
        ident: "TEXTBOX_TEXT_SIZE",
        hop: Hop::RttiSlot {
            class: ".?AVTextBox@MyGUI@@",
            slot: TEXTBOX_TEXT_SIZE_SLOT,
        },
    },
    SpecFunction {
        name: "GuiBase::vf6 (finds a widget by name under the GUI's root), MainMenuRootGui's",
        ident: "MAIN_MENU_ROOT_FIND",
        hop: Hop::RttiSlot {
            class: ".?AVMainMenuRootGui@@",
            slot: MAIN_MENU_ROOT_FIND_SLOT,
        },
    },
    SpecFunction {
        name: "MyGUI::TextBox::getTextRegion",
        ident: "TEXTBOX_TEXT_REGION",
        hop: Hop::RttiSlot {
            class: ".?AVTextBox@MyGUI@@",
            slot: TEXTBOX_TEXT_REGION_SLOT,
        },
    },
    SpecFunction {
        name: "getItemsForCategory (the character menu's item list)",
        ident: "ITEMS_FOR_CATEGORY",
        hop: Hop::ByHash {
            seed: "category test before the Empty entry",
        },
    },
    SpecFunction {
        name: "the customization manager's init (it calls the item loader)",
        ident: "CUSTOMIZATION_INIT",
        hop: Hop::ByHash {
            seed: "item loader call",
        },
    },
    SpecFunction {
        name: "the customization item loader",
        ident: "ITEM_LOADER",
        hop: Hop::CallIn {
            function: "CUSTOMIZATION_INIT",
            offset: 0x341,
        },
    },
    SpecFunction {
        name: "unordered_map<uuid, Item>::emplace (the item map's insert)",
        ident: "ITEM_INSERT",
        hop: Hop::CallIn {
            function: "ITEM_LOADER",
            offset: 0x14d2,
        },
    },
    SpecFunction {
        name: "vector<T*>::_Emplace_reallocate (a full list's growth)",
        ident: "POINTER_VECTOR_GROW",
        hop: Hop::CallIn {
            function: "ITEM_LOADER",
            offset: 0x1512,
        },
    },
    SpecFunction {
        name: "the customization sanitizer (it calls the integrity check)",
        ident: "CUSTOMIZATION_SANITIZE",
        hop: Hop::ByHash {
            seed: "integrity check call",
        },
    },
    SpecFunction {
        name: "the customization item's integrity check",
        ident: "ITEM_INTEGRITY",
        hop: Hop::CallIn {
            function: "CUSTOMIZATION_SANITIZE",
            offset: 0x1c6,
        },
    },
    SpecFunction {
        name: "the game's folder setup (it registers the folder variables)",
        ident: "DIRECTORY_SETUP",
        hop: Hop::ByHash {
            seed: "content register call",
        },
    },
    SpecFunction {
        name: "DirectoryManager::register",
        ident: "CONTENT_REGISTER",
        hop: Hop::CallIn {
            function: "DIRECTORY_SETUP",
            offset: 0x1c8e,
        },
    },
    SpecFunction {
        name: "the character menu's tile delegates (it hands the tile draw over)",
        ident: "TILE_DRAW_SETUP",
        hop: Hop::ByHash {
            seed: "tile draw delegate",
        },
    },
    SpecFunction {
        name: "the character menu's tile draw",
        ident: "TILE_DRAW",
        hop: Hop::LeaIn {
            function: "TILE_DRAW_SETUP",
            offset: 0x820,
        },
    },
    SpecFunction {
        name: "castType<ImageBox>",
        ident: "IMAGE_BOX_CAST",
        hop: Hop::CallIn {
            function: "TILE_DRAW",
            offset: 0x179,
        },
    },
    SpecFunction {
        name: "MyGUI::Widget::findWidget (as the tile draw calls it)",
        ident: "TILE_WIDGET_FIND",
        hop: Hop::CallIn {
            function: "TILE_DRAW",
            offset: 0x16f,
        },
    },
    SpecFunction {
        name: "MyGUI::ImageBox::setItemName",
        ident: "IMAGE_BOX_SET_ITEM_NAME",
        hop: Hop::CallIn {
            function: "TILE_DRAW",
            offset: 0x3fd,
        },
    },
    SpecFunction {
        name: "MyGUI::ImageBox::setImageTexture",
        ident: "IMAGE_BOX_SET_TEXTURE",
        hop: Hop::ByHash {
            seed: "ImageBox set texture",
        },
    },
    SpecFunction {
        name: "the character menu's pick",
        ident: "TILE_PICK",
        hop: Hop::LeaIn {
            function: "TILE_DRAW_SETUP",
            offset: 0x877,
        },
    },
    SpecFunction {
        name: "MyGUI::ItemBox::redrawAllItems",
        ident: "ITEM_BOX_REDRAW",
        hop: Hop::CallIn {
            function: "TILE_PICK",
            offset: 0x2ea,
        },
    },
    SpecFunction {
        name: "castType<Button>",
        ident: "BUTTON_CAST",
        hop: Hop::CallIn {
            function: "TILE_DRAW",
            offset: 0xb0,
        },
    },
    SpecFunction {
        name: "MyGUI::Button::setStateSelected",
        ident: "BUTTON_SET_STATE_SELECTED",
        hop: Hop::CallIn {
            function: "TILE_DRAW",
            offset: 0xe1,
        },
    },
    SpecFunction {
        name: "MyGUI::SkinItem::_setTextureName (setImageTexture's tail)",
        ident: "SKIN_SET_TEXTURE_NAME",
        hop: Hop::JumpIn {
            function: "IMAGE_BOX_SET_TEXTURE",
            offset: 0x88,
        },
    },
    SpecFunction {
        name: "MyGUI::texture_utility::getTextureSize",
        ident: "TEXTURE_SIZE",
        hop: Hop::CallIn {
            function: "IMAGE_BOX_SET_TEXTURE",
            offset: 0x34,
        },
    },
    SpecFunction {
        name: "the character file's save (it serializes the customization)",
        ident: "CHARACTER_SAVE",
        hop: Hop::ByHash {
            seed: "character save serialize call",
        },
    },
    SpecFunction {
        name: "the customization serializer",
        ident: "CHARACTER_SERIALIZE",
        hop: Hop::CallIn {
            function: "CHARACTER_SAVE",
            offset: 0x75,
        },
    },
    SpecFunction {
        name: "the character file's load (it deserializes the customization)",
        ident: "CHARACTER_LOAD",
        hop: Hop::ByHash {
            seed: "character load deserialize call",
        },
    },
    SpecFunction {
        name: "the customization deserializer",
        ident: "CHARACTER_DESERIALIZE",
        hop: Hop::CallIn {
            function: "CHARACTER_LOAD",
            offset: 0x177,
        },
    },
    SpecFunction {
        name: "the client's join packet (name, customization, Steam inventory)",
        ident: "JOIN_PACKET",
        hop: Hop::ByHash {
            seed: "join packet serialize call",
        },
    },
    SpecFunction {
        name: "the client's customization change, sent to the host",
        ident: "CHARACTER_CHANGE_SEND",
        hop: Hop::ByHash {
            seed: "character change serialize call",
        },
    },
    SpecFunction {
        name: "a Player's network serialize (the host's broadcast)",
        ident: "PLAYER_SERIALIZE",
        hop: Hop::ByHash {
            seed: "player serialize call",
        },
    },
    SpecFunction {
        name: "the host's customization change handler",
        ident: "HOST_CHARACTER_CHANGE",
        hop: Hop::ByHash {
            seed: "host character change deserialize call",
        },
    },
    SpecFunction {
        name: "a Player's network deserialize",
        ident: "PLAYER_DESERIALIZE",
        hop: Hop::ByHash {
            seed: "player deserialize call",
        },
    },
    SpecFunction {
        name: "the host's join handler",
        ident: "HOST_JOIN",
        hop: Hop::ByHash {
            seed: "host join deserialize call",
        },
    },
    SpecFunction {
        name: "the world update (it ticks the PlayerManager)",
        ident: "WORLD_UPDATE",
        hop: Hop::ByHash {
            seed: "player manager tick call",
        },
    },
    SpecFunction {
        name: "the PlayerManager's tick",
        ident: "PLAYER_MANAGER_TICK",
        hop: Hop::CallIn {
            function: "WORLD_UPDATE",
            offset: 0x301,
        },
    },
    SpecFunction {
        name: "the PlayerManager's pass after its tick (it looks players up by id)",
        ident: "PLAYER_MANAGER_LOOKUPS",
        hop: Hop::CallIn {
            function: "PLAYER_MANAGER_TICK",
            offset: 0x291,
        },
    },
    SpecFunction {
        name: "the PlayerManager's player lookup by id",
        ident: "PLAYER_LOOKUP",
        hop: Hop::CallIn {
            function: "PLAYER_MANAGER_LOOKUPS",
            offset: 0x27b,
        },
    },
    SpecFunction {
        name: "a mod's folder registration",
        ident: "MOD_FOLDER_REGISTER",
        hop: Hop::ByHash {
            seed: "mod folder directories read",
        },
    },
    SpecFunction {
        name: "the world editor's update (it centres the terrain surface)",
        ident: "WORLD_EDITOR_UPDATE",
        hop: Hop::ByHash {
            seed: "world editor centre call",
        },
    },
    SpecFunction {
        name: "the terrain surface's SetCentre",
        ident: "SURFACE_SET_CENTRE",
        hop: Hop::CallIn {
            function: "WORLD_EDITOR_UPDATE",
            offset: 0x394,
        },
    },
    SpecFunction {
        name: "the terrain surface's finish (it reads the ground's and the objects' parts)",
        ident: "SURFACE_FINISH",
        hop: Hop::CallIn {
            function: "WORLD_EDITOR_UPDATE",
            offset: 0x39d,
        },
    },
    SpecFunction {
        name: "the world editor's world open (it keeps the world's bounds)",
        ident: "WORLD_EDITOR_OPEN",
        hop: Hop::ByHash {
            seed: "world editor open",
        },
    },
    SpecFunction {
        name: "the ground's window (it reads the ground's mode)",
        ident: "GROUND_WINDOW",
        hop: Hop::ByHash {
            seed: "ground window",
        },
    },
    SpecFunction {
        name: "the objects' window (it reads the objects' mode)",
        ident: "ASSETS_WINDOW",
        hop: Hop::ByHash {
            seed: "assets window",
        },
    },
    SpecFunction {
        name: "WorldData's load (it checks the world's size)",
        ident: "WORLD_DATA_LOAD",
        hop: Hop::ByHash {
            seed: "world size checks",
        },
    },
    SpecFunction {
        name: "the world settings' builder (it decides a world's static terrain)",
        ident: "WORLD_SETTINGS_BUILD",
        hop: Hop::ByHash {
            seed: "world settings done",
        },
    },
    SpecFunction {
        name: "the surface's job body (it runs the ground's, the objects' and the water's windows)",
        ident: "SURFACE_WINDOWS",
        hop: Hop::ByHash {
            seed: "surface windows assets call",
        },
    },
    SpecFunction {
        name: "the surface's centre now (SetCentre, then the three windows at once)",
        ident: "SURFACE_CENTRE_NOW",
        hop: Hop::ByHash {
            seed: "surface centre now assets call",
        },
    },
    SpecFunction {
        name: "the world editor's New World window (it makes the size buttons)",
        ident: "NEW_WORLD_WINDOW",
        hop: Hop::ByHash {
            seed: "new world last button call",
        },
    },
    SpecFunction {
        name: "the New World window's button maker",
        ident: "NEW_WORLD_BUTTON",
        hop: Hop::CallIn {
            function: "NEW_WORLD_WINDOW",
            offset: 0x27d,
        },
    },
    SpecFunction {
        name: "the New World window's push of a button into a full vector",
        ident: "NEW_WORLD_BUTTONS_GROW",
        hop: Hop::CallIn {
            function: "NEW_WORLD_WINDOW",
            offset: 0x267,
        },
    },
    SpecFunction {
        name: "MyGUI::Widget::getClientWidget",
        ident: "WIDGET_CLIENT",
        hop: Hop::CallIn {
            function: "NEW_WORLD_BUTTON",
            offset: 0x44,
        },
    },
    SpecFunction {
        name: "a New World button's click",
        ident: "NEW_WORLD_CLICK",
        hop: Hop::ByHash {
            seed: "new world click call",
        },
    },
    SpecFunction {
        name: "the world editor's NewWorld",
        ident: "NEW_WORLD",
        hop: Hop::CallIn {
            function: "NEW_WORLD_CLICK",
            offset: 0x257,
        },
    },
    SpecFunction {
        name: "the world editor's world reset (it takes the new bounds)",
        ident: "WORLD_RESET",
        hop: Hop::CallIn {
            function: "NEW_WORLD",
            offset: 0x48,
        },
    },
    SpecFunction {
        name: "the unsaved-changes prompt's yes of a New World button",
        ident: "NEW_WORLD_PROMPT",
        hop: Hop::ByHash {
            seed: "new world prompt call",
        },
    },
    SpecFunction {
        name: "MyGUI::EditBox::getCaption",
        ident: "EDIT_BOX_GET_CAPTION",
        hop: Hop::RttiSlot {
            class: ".?AVEditBox@MyGUI@@",
            slot: EDIT_BOX_GET_CAPTION_SLOT,
        },
    },
    SpecFunction {
        name: "the world editor's GUI build (it adds the toolbars' items)",
        ident: "EDITOR_TOOLBAR",
        hop: Hop::ByHash {
            seed: "editor redo add call",
        },
    },
    SpecFunction {
        name: "the editor toolbar's add of an item",
        ident: "TOOLBAR_ADD",
        hop: Hop::CallIn {
            function: "EDITOR_TOOLBAR",
            offset: 0x1146,
        },
    },
    SpecFunction {
        name: "the editor toolbar's button helper (Share World's)",
        ident: "TOOLBAR_BUTTON",
        hop: Hop::CallIn {
            function: "EDITOR_TOOLBAR",
            offset: 0x11d9,
        },
    },
    SpecFunction {
        name: "std::string::assign(const char*)",
        ident: "STRING_ASSIGN",
        hop: Hop::CallIn {
            function: "EDITOR_TOOLBAR",
            offset: 0x1248,
        },
    },
    SpecFunction {
        name: "UgcWorld's destructor (a world's content item)",
        ident: "WORLD_ITEM_DESTROY",
        hop: Hop::RttiSlot {
            class: ".?AVUgcWorld@@",
            slot: 0,
        },
    },
    SpecFunction {
        name: "the world editor's save",
        ident: "EDITOR_SAVE",
        hop: Hop::ByHash {
            seed: "editor save",
        },
    },
    SpecFunction {
        name: "the save of a document that changed (the world editor's save of its world)",
        ident: "DOCUMENT_SAVE",
        hop: Hop::CallIn {
            function: "EDITOR_SAVE",
            offset: 0xb17,
        },
    },
    SpecFunction {
        name: "the free of a data value (the old copy's, once the document save has a new one)",
        ident: "DATA_FREE",
        hop: Hop::CallIn {
            function: "DOCUMENT_SAVE",
            offset: 0x215,
        },
    },
    SpecFunction {
        name: "the world editor's open with checks (AutoOpen's)",
        ident: "EDITOR_OPEN_CHECKED",
        hop: Hop::ByHash {
            seed: "editor open editor read",
        },
    },
    SpecFunction {
        name: "the world editor's LastOpenFile setter",
        ident: "LAST_OPEN_SET",
        hop: Hop::CallIn {
            function: "EDITOR_OPEN_CHECKED",
            offset: 0x6b,
        },
    },
    SpecFunction {
        name: "the content manager's item by path",
        ident: "CONTENT_BY_PATH",
        hop: Hop::CallIn {
            function: "EDITOR_OPEN_CHECKED",
            offset: 0x1d8,
        },
    },
    SpecFunction {
        name: "a content item's id",
        ident: "CONTENT_ID",
        hop: Hop::CallIn {
            function: "EDITOR_OPEN_CHECKED",
            offset: 0x1fa,
        },
    },
    SpecFunction {
        name: "WorldBuilderState's next state",
        ident: "WORLD_BUILDER_NEXT",
        hop: Hop::RttiSlot {
            class: ".?AVWorldBuilderState@@",
            slot: NEXT_STATE_SLOT,
        },
    },
    SpecFunction {
        name: "PlayState's next state",
        ident: "PLAY_STATE_NEXT",
        hop: Hop::RttiSlot {
            class: ".?AVPlayState@@",
            slot: NEXT_STATE_SLOT,
        },
    },
    SpecFunction {
        name: "TileEditorState's next state",
        ident: "TILE_EDITOR_NEXT",
        hop: Hop::RttiSlot {
            class: ".?AVTileEditorState@@",
            slot: NEXT_STATE_SLOT,
        },
    },
    SpecFunction {
        name: "the start info's fill (the Creative menu's Create)",
        ident: "START_FILL",
        hop: Hop::ByHash { seed: "start fill" },
    },
    SpecFunction {
        name: "the registrar of sm.character's bindings",
        ident: "CHARACTER_BINDINGS_REGISTER",
        hop: Hop::ByHash {
            seed: "character bindings table",
        },
    },
    SpecFunction {
        name: "the registrar of the world's bindings",
        ident: "WORLD_BINDINGS_REGISTER",
        hop: Hop::ByHash {
            seed: "world bindings table",
        },
    },
    SpecFunction {
        name: "the registrar of sm.physics's bindings",
        ident: "PHYSICS_BINDINGS_REGISTER",
        hop: Hop::ByHash {
            seed: "physics bindings table",
        },
    },
    SpecFunction {
        name: "the world editor's AutoOpen (it opens the last file and shows the World Browser or not)",
        ident: "AUTO_OPEN",
        hop: Hop::ByHash {
            seed: "editor auto open browser call",
        },
    },
    SpecFunction {
        name: "the World Browser's show or hide",
        ident: "BROWSER_SHOW",
        hop: Hop::CallIn {
            function: "AUTO_OPEN",
            offset: 0x1b6,
        },
    },
    SpecFunction {
        name: "the tile builder's NodeEntityType destructor (it sets the render culling's node list to none)",
        ident: "NODE_ENTITY_TYPE_DESTROY",
        hop: Hop::ByHash {
            seed: "node culling id read",
        },
    },
    SpecFunction {
        name: "the entity registry's component lookup",
        ident: "ENTITY_COMPONENT",
        hop: Hop::CallIn {
            function: "NODE_ENTITY_TYPE_DESTROY",
            offset: 0xad,
        },
    },
    SpecFunction {
        name: "TileEditorState's load (it makes the TileEditor and keeps it)",
        ident: "TILE_EDITOR_LOAD",
        hop: Hop::RttiSlot {
            class: ".?AVTileEditorState@@",
            slot: TILE_EDITOR_LOAD_SLOT,
        },
    },
    SpecFunction {
        name: "the TileEditor's factory",
        ident: "TILE_EDITOR_MAKE",
        hop: Hop::CallIn {
            function: "TILE_EDITOR_LOAD",
            offset: 0x157,
        },
    },
    SpecFunction {
        name: "the TileEditor's constructor (it sets the camera)",
        ident: "TILE_EDITOR_CONSTRUCT",
        hop: Hop::CallIn {
            function: "TILE_EDITOR_MAKE",
            offset: 0x56,
        },
    },
    SpecFunction {
        name: "the tile editor's New Tile window (it makes the size buttons)",
        ident: "NEW_TILE_WINDOW",
        hop: Hop::ByHash {
            seed: "new tile last button call",
        },
    },
    SpecFunction {
        name: "the New Tile window's button maker",
        ident: "NEW_TILE_BUTTON",
        hop: Hop::CallIn {
            function: "NEW_TILE_WINDOW",
            offset: 0x135,
        },
    },
    SpecFunction {
        name: "a New Tile button's click",
        ident: "NEW_TILE_CLICK",
        hop: Hop::ByHash {
            seed: "new tile click call",
        },
    },
    SpecFunction {
        name: "the tile editor's RequestNewTile",
        ident: "NEW_TILE_REQUEST",
        hop: Hop::CallIn {
            function: "NEW_TILE_CLICK",
            offset: 0x27,
        },
    },
    SpecFunction {
        name: "the New Tile window's second widget, which the click hides with it",
        ident: "NEW_TILE_SHOWN_WITH",
        hop: Hop::CallIn {
            function: "NEW_TILE_CLICK",
            offset: 0x3e,
        },
    },
    SpecFunction {
        name: "the TileEditor's GUI build (its toolbar and menus)",
        ident: "TILE_EDITOR_GUI",
        hop: Hop::ByHash {
            seed: "tile toolbar last add call",
        },
    },
    SpecFunction {
        name: "the tile editor File menu's Save",
        ident: "TILE_SAVE_MENU",
        hop: Hop::ByHash {
            seed: "tile save menu check call",
        },
    },
    SpecFunction {
        name: "the tile editor's check before a save (it asks about unsaved assets, then calls on)",
        ident: "TILE_SAVE_CHECK",
        hop: Hop::CallIn {
            function: "TILE_SAVE_MENU",
            offset: 0x3e,
        },
    },
    SpecFunction {
        name: "the File menu Save's then",
        ident: "TILE_SAVE_THEN",
        hop: Hop::ByHash {
            seed: "tile save then call",
        },
    },
    SpecFunction {
        name: "the tile editor's save",
        ident: "TILE_SAVE",
        hop: Hop::CallIn {
            function: "TILE_SAVE_THEN",
            offset: 0x40,
        },
    },
    SpecFunction {
        name: "the tile editor's save of a named tile, kept for the editor's update (1.1)",
        ident: "TILE_SAVE_KEPT",
        hop: Hop::CallIn {
            function: "TILE_SAVE",
            offset: 0x80b,
        },
    },
    SpecFunction {
        name: "the tile editor's Save As window",
        ident: "TILE_SAVE_AS",
        hop: Hop::CallIn {
            function: "TILE_SAVE",
            offset: 0x81c,
        },
    },
    SpecFunction {
        name: "a tile's path (its folder and its name)",
        ident: "TILE_PATH",
        hop: Hop::CallIn {
            function: "TILE_SAVE",
            offset: 0x11a,
        },
    },
    SpecFunction {
        name: "the world editor's window build (its World Browser and New World window)",
        ident: "EDITOR_WINDOWS",
        hop: Hop::ByHash {
            seed: "new world window store",
        },
    },
    SpecFunction {
        name: "CharacterCustomizationMenu::vf9 (the character menu's update; it loads the player's customization)",
        ident: "CHARACTER_MENU_UPDATE",
        hop: Hop::RttiSlot {
            class: ".?AVCharacterCustomizationMenu@@",
            slot: CHARACTER_MENU_UPDATE_SLOT,
        },
    },
    SpecFunction {
        name: "CharacterCustomizationGui::vf1 (the character menu's build; it makes the gender radio group)",
        ident: "CHARACTER_GUI_BUILD",
        hop: Hop::RttiSlot {
            class: ".?AVCharacterCustomizationGui@@",
            slot: CHARACTER_GUI_BUILD_SLOT,
        },
    },
    SpecFunction {
        name: "the radio group's maker (a shared_ptr to a new group over a vector of buttons)",
        ident: "GENDER_GROUP_MAKE",
        hop: Hop::CallIn {
            function: "CHARACTER_GUI_BUILD",
            offset: 0xc00,
        },
    },
    SpecFunction {
        name: "the radio group's constructor (it subscribes its select to each button)",
        ident: "GENDER_GROUP_CONSTRUCT",
        hop: Hop::CallIn {
            function: "GENDER_GROUP_MAKE",
            offset: 0xb2,
        },
    },
    SpecFunction {
        name: "the radio group's select",
        ident: "GENDER_GROUP_SELECT",
        hop: Hop::LeaIn {
            function: "GENDER_GROUP_CONSTRUCT",
            offset: 0x6d,
        },
    },
    SpecFunction {
        name: "the customization descriptions' constructor (it loads the descriptions twice)",
        ident: "DESCRIPTIONS_INIT",
        hop: Hop::ByHash {
            seed: "descriptions load call",
        },
    },
    SpecFunction {
        name: "the customization descriptions' reload (it clears them and loads them twice)",
        ident: "DESCRIPTIONS_RELOAD",
        hop: Hop::ByHash {
            seed: "descriptions reload call",
        },
    },
    SpecFunction {
        name: "the customization descriptions' load of one file",
        ident: "DESCRIPTIONS_LOAD",
        hop: Hop::CallIn {
            function: "DESCRIPTIONS_INIT",
            offset: 0x9e,
        },
    },
    SpecFunction {
        name: "map<uuid, Description>::try_emplace (the load's insert-or-find)",
        ident: "DESCRIPTION_INSERT",
        hop: Hop::CallIn {
            function: "DESCRIPTIONS_LOAD",
            offset: 0x2ac,
        },
    },
    SpecFunction {
        name: "std::string's copy constructor, as the load copies a title",
        ident: "STRING_COPY",
        hop: Hop::CallIn {
            function: "DESCRIPTIONS_LOAD",
            offset: 0x27d,
        },
    },
    SpecFunction {
        name: "std::string's move assignment, as the load sets a title",
        ident: "STRING_MOVE_ASSIGN",
        hop: Hop::CallIn {
            function: "DESCRIPTIONS_LOAD",
            offset: 0x2c0,
        },
    },
    SpecFunction {
        name: "std::string's destructor, as the load drops its copy",
        ident: "STRING_DESTROY",
        hop: Hop::CallIn {
            function: "DESCRIPTIONS_LOAD",
            offset: 0x2df,
        },
    },
    SpecFunction {
        name: "the character parts' load by path (it loads a part and adds it)",
        ident: "CHARACTER_PART_LOAD_ADD",
        hop: Hop::ByHash {
            seed: "character part load call",
        },
    },
    SpecFunction {
        name: "the character parts' load by id, for an id that has no part yet",
        ident: "CHARACTER_PART_LOAD_BY_ID",
        hop: Hop::ByHash {
            seed: "character part load by id call",
        },
    },
    SpecFunction {
        name: "the character part load from a rend",
        ident: "CHARACTER_PART_LOAD",
        hop: Hop::CallIn {
            function: "CHARACTER_PART_LOAD_ADD",
            offset: 0x24,
        },
    },
    SpecFunction {
        name: "MyGUI::Button::setPropertyOverride (its slot gives the MODS button's vtable)",
        ident: "BUTTON_PROPERTY",
        hop: Hop::RttiSlot {
            class: ".?AVButton@MyGUI@@",
            slot: WIDGET_PROPERTY_SLOT,
        },
    },
    SpecFunction {
        name: "MyGUI::ImageBox::setPropertyOverride (its slot gives the MODS button icon's vtable)",
        ident: "IMAGE_BOX_PROPERTY",
        hop: Hop::RttiSlot {
            class: ".?AVImageBox@MyGUI@@",
            slot: WIDGET_PROPERTY_SLOT,
        },
    },
];

/// The functions that index a table off the image base. The base's RIP-relative read is masked like any other field.
/// A switch's jump table of RVAs lies inside the function: the table read and its entries are hashed as their distance
/// from the root, so the function may move whole, but an entry that leads elsewhere fails the match. A data table lies
/// outside the code (the objects window's radii and cells per graphics setting, the item loader's table): each read's
/// displacement, an RVA, is hashed as its distance from the first such read's, so the data may move whole.
pub const READS_IMAGE_BASE: [&str; 5] = [
    "PHYSICS_CAPTION_SELECTION",
    "CONTACT_PROCESSED",
    "TRIGGER_LOOK",
    "ITEM_LOADER",
    "ASSETS_WINDOW",
];

pub const PLACES: [SpecPlace; 289] = [
    place("SOLVE_MLCP", "SOLVE_MLCP", "solveMLCP", 0),
    place(
        "COPY_LOWER_TO_UPPER",
        "COPY_LOWER_TO_UPPER",
        "copyLowerToUpperTriangle entry",
        14,
    ),
    place("FORMATION", "CREATE_MLCP_FAST", "formation site", 14),
    place(
        "FORMATION_RESUME",
        "CREATE_MLCP_FAST",
        "formation resume",
        0,
    ),
    place(
        "FORMATION_SKIP_TO",
        "CREATE_MLCP_FAST",
        "formation skip-to",
        0,
    ),
    place(
        "FORMATION_INFO_LOAD",
        "CREATE_MLCP_FAST",
        "formation infoGlobal load",
        8,
    ),
    place(
        "FORMATION_CONTACT_ROWS_LOAD",
        "CREATE_MLCP_FAST",
        "formation contact rows load",
        8,
    ),
    place(
        "FORMATION_SKIP_SETUP_0",
        "CREATE_MLCP_FAST",
        "formation row count load",
        7,
    ),
    place(
        "FORMATION_SKIP_SETUP_1",
        "CREATE_MLCP_FAST",
        "formation storage address",
        7,
    ),
    place("ACTIVATE", "ACTIVATE", "activate entry", 48),
    place(
        "BEARING_WAKE_A",
        "BEARING_MOTOR_UPDATE",
        "bearing wake rbA",
        5,
    ),
    place(
        "BEARING_WAKE_B",
        "BEARING_MOTOR_UPDATE",
        "bearing wake rbB",
        5,
    ),
    place("PISTON_WAKE", "PISTON_MOTOR_UPDATE", "piston wake", 5),
    place("HINGE_ANGLE", "HINGE_ANGLE", "getHingeAngle", 0),
    place(
        "SET_MOTOR_VELOCITY",
        "BEARING_SET_MOTOR_VELOCITY",
        "setMotorVelocity prologue",
        0,
    ),
    place("MOTOR_UPDATE", "BEARING_MOTOR_UPDATE", "motor update", 0),
    place(
        "HOLD_LOOP_CALLS_0",
        "CONTROLLER_HOLD_LOOP",
        "Controller hold loop call",
        6,
    ),
    place(
        "HOLD_LOOP_CALLS_1",
        "SEAT_HOLD_LOOP",
        "seat steering hold loop call",
        6,
    ),
    place("ADD_MANIFOLDS", "ADD_MANIFOLDS", "addManifoldsToIslands", 0),
    place(
        "BUILD_AND_PROCESS",
        "BUILD_AND_PROCESS",
        "buildAndProcessIslands",
        0,
    ),
    place("GET_ISLAND", "GET_ISLAND", "getIsland", 0),
    place(
        "ALIGNED_ALLOC",
        "ALIGNED_ALLOC",
        "btAlignedAllocInternal",
        0,
    ),
    place("ALIGNED_FREE", "ALIGNED_FREE", "btAlignedFreeInternal", 0),
    place("NEEDS_RESPONSE", "NEEDS_RESPONSE", "needsResponse", 0),
    place("NUM_MANIFOLDS", "NUM_MANIFOLDS", "getNumManifolds", 0),
    place(
        "MANIFOLD_BY_INDEX",
        "MANIFOLD_BY_INDEX",
        "getManifoldByIndexInternal",
        0,
    ),
    place(
        "MANIFOLD_POINTER",
        "MANIFOLD_POINTER",
        "getInternalManifoldPointer",
        0,
    ),
    place("TRAVERSAL", "TREE_TRAVERSAL", "tree-pair traversal", 0),
    place("LEAF", "TREE_LEAF", "tree-pair leaf callback", 0),
    place(
        "CALL_SITE",
        "TREE_TRAVERSAL_CALLER",
        "tree-pair traversal call",
        5,
    ),
    place("LEAF_SITE", "TREE_TRAVERSAL", "tree-pair leaf call", 5),
    place("PHYSICS_INIT", "PHYSICS_INIT", "physics init", 0),
    place(
        "PHYSICS_INIT_CALL",
        "PHYSICS_INIT_CALLER",
        "physics init call",
        5,
    ),
    place(
        "CONTACT_ADDED_STORE",
        "PHYSICS_INIT",
        "contact-added store",
        7,
    ),
    place(
        "CONTACT_ADDED",
        "CONTACT_ADDED",
        "contact-added callback",
        0,
    ),
    place(
        "CONVEX_PROCESS",
        "CONVEX_PROCESS",
        "convex-convex processCollision",
        0,
    ),
    place(
        "CONTACT_PROCESSED",
        "CONTACT_PROCESSED",
        "contact-processed callback",
        0,
    ),
    place("BODY_LOOKUP", "BODY_LOOKUP", "body lookup by id", 16),
    place("IMPULSE_TURN", "IMPULSE_TURN", "impulse queue turn", 0),
    place(
        "IMPULSE_TURN_CALL",
        "IMPULSE_TURN_CALLER",
        "impulse queue turn call",
        5,
    ),
    place("COMPOUND_WALK", "COMPOUND_WALK", "compound walk", 0),
    place(
        "COMPOUND_WALK_CALL",
        "COMPOUND_PROCESS",
        "compound walk call",
        5,
    ),
    place(
        "COMPOUND_LEAF",
        "COMPOUND_LEAF",
        "compound leaf function",
        0,
    ),
    place(
        "COMPOUND_LEAF_CALL",
        "COMPOUND_WALK",
        "compound leaf call",
        5,
    ),
    place(
        "COMPOUND_ADD_CHILD",
        "COMPOUND_ADD_CHILD",
        "compound child add",
        0,
    ),
    place(
        "COMPOUND_PROCESS",
        "COMPOUND_PROCESS",
        "compound process",
        0,
    ),
    place(
        "COMPOUND_MANIFOLDS",
        "COMPOUND_MANIFOLDS",
        "compound manifolds",
        0,
    ),
    place("TRIGGER_LOOK", "TRIGGER_LOOK", "trigger look", 0),
    place("CULL_TASKS_CALL", "CULL_VIEW", "part cull tasks call", 5),
    place("CULL_WIDE_LOAD", "CULL_TASKS", "wide part cull load", 7),
    place("CULL_WIDE", "CULL_WIDE", "wide part cull", 0),
    place("CULL_NARROW_LOAD", "CULL_TASKS", "narrow part cull load", 7),
    place("CULL_NARROW", "CULL_NARROW", "narrow part cull", 0),
    place("WATER_LOOP_CALL", "WATER_TICK", "water loop call", 5),
    place("WATER_LOOP", "WATER_LOOP", "water loop", 0),
    place("BODY_TRANSFORM", "BODY_TRANSFORM", "body transform", 0),
    place("PART_PLACE", "PART_PLACE", "part place", 0),
    place("MATRIX_ROTATION", "MATRIX_ROTATION", "matrix rotation", 0),
    place("RIGID_FIND_CALL", "WATER_LOOP", "water body call", 5),
    place("DENSITIES_READ", "WATER_LOOP", "water densities read", 7),
    place("PART_FLAGS_CALL", "WATER_LOOP", "water flags call", 5),
    place("WORLDS_READ", "WATER_LOOP", "water worlds read", 7),
    place("IMPULSE_PUSH_CALL", "WATER_LOOP", "water push call", 5),
    place(
        "FLAGS_LISTENER_READ",
        "PART_FLAGS",
        "flags listener read",
        7,
    ),
    place(
        "TREE_INSERT_LEAF_CALL",
        "TREE_INSERT",
        "tree insert leaf call",
        5,
    ),
    place(
        "TREE_INSERT_LEAF",
        "TREE_INSERT_LEAF",
        "tree insert leaf",
        0,
    ),
    place("SENSOR_SWEEP_CALL", "SENSOR_LOOK", "sensor sweep call", 5),
    place("SENSOR_SWEEP", "SENSOR_SWEEP", "sensor sweep", 0),
    place("SWEEP_STEP", "SWEEP_STEP", "sensor sweep step", 0),
    place("RIGID_MADE", "RIGID_MADE", "rigid body made", 0),
    place(
        "OBJECT_VTABLE_LEA",
        "OBJECT_MADE",
        "collision object vtable",
        7,
    ),
    place(
        "BODY_ARGUMENT_CALL",
        "GET_SHAPES",
        "script body argument call",
        5,
    ),
    place("BODY_ARGUMENT", "BODY_ARGUMENT", "script body argument", 0),
    place("LIFTABLE", "LIFTABLE", "script shape liftable", 0),
    place("SHAPE_FLAGS", "SHAPE_FLAGS", "shape flags", 0),
    place("LIFT_PLACE_ASKED", "PUT_ON_LIFT", "lift place asked", 5),
    place("LIFT_PLACE", "LIFT_PLACE", "lift place", 0),
    place("BOXES_MEET_CALL", "LIFT_PLACE", "lift place boxes meet", 5),
    place("BOX_TURNED", "BOX_TURNED", "lift place box turned", 0),
    place(
        "CREATION_BODIES_CALL",
        "LIFT_PLACE",
        "creation bodies call",
        5,
    ),
    place("CREATION_BODIES", "CREATION_BODIES", "creation bodies", 0),
    place("CONTACT_PAIR_CALL", "CONTACT_VISIT", "contact pair call", 5),
    place("CONTACT_PAIR", "CONTACT_PAIR", "contact pair", 0),
    place("CELL_ADD_CALL", "SHAPE_CELLS", "cell add call", 5),
    place("CELL_ADD", "CELL_ADD", "cell add", 0),
    place("CELL_HASH", "CELL_HASH", "cell hash", 0),
    place("CELL_FIND", "CELL_FIND", "cell find", 0),
    place("CELL_PUSH", "CELL_PUSH", "cell push", 0),
    place("CELL_MARK", "CELL_MARK", "cell mark", 0),
    place("THRUSTER_RAY_CALL", "THRUSTER_STEP", "thruster ray call", 5),
    place("PHYSICS_RAY", "PHYSICS_RAY", "physics ray", 0),
    place("EFFECT_PLAYS", "EFFECT_PLAYS", "effect plays", 0),
    place("LISTS_CALL", "PART_LISTS", "texture mark lists call", 5),
    place("LIST_CALL", "LIST_TASK", "texture mark list call", 5),
    place("LIST_PARTS", "LIST_PARTS", "texture mark list", 0),
    place(
        "RESERVE_MARK_CALL",
        "PART_LEVEL",
        "texture mark first call",
        5,
    ),
    place("SHOWN_MARK_CALL", "PART_LEVEL", "texture mark last call", 5),
    place("LEVEL_MARK", "LEVEL_MARK", "texture mark", 0),
    place(
        "FIRST_WALK_CALL",
        "CONTROLLER_WALKS",
        "light place first walk",
        5,
    ),
    place(
        "LAST_WALK_CALL",
        "CONTROLLER_WALKS",
        "light place last walk",
        5,
    ),
    place("CONTROLLER_WALK", "CONTROLLER_WALK", "light place walk", 0),
    place("BODY_PLACE", "BODY_PLACE", "light place body", 0),
    place("EFFECT_DRAWN", "EFFECT_DRAWN", "light place drawn", 0),
    place("WELD_FLAGS_CALL", "WELD_AIM", "weld aim flags call", 5),
    place("ROW_ITERATIONS", "ROW_ITERATIONS", "row iterations", 0),
    place(
        "ROW_BOTH_LIMITS",
        "ROW_BOTH_LIMITS",
        "row function with two limits",
        0,
    ),
    place(
        "ROW_LOWER_LIMIT",
        "ROW_LOWER_LIMIT",
        "row function with a lower limit",
        0,
    ),
    place("TRIGGERS_READ", "PHYSICS_STEP", "triggers read", 7),
    place("WORLD_LEVEL_READ", "PHYSICS_STEP", "world level read", 6),
    place("WORLD_DROP", "PHYSICS_STEP", "world drop", 0),
    place("WORLD_SKIP", "PHYSICS_STEP", "world skip", 0),
    place("SETTING_CHECK", "HANG_CHECK", "setting check", 9),
    place("SETTING_DROP", "HANG_CHECK", "setting drop", 0),
    place("SETTING_SKIP", "HANG_CHECK", "setting skip", 0),
    place(
        "PHYSICS_ROW_PUSH",
        "GAMEPLAY_OPTIONS_BUILD",
        "physics row push call",
        5,
    ),
    place(
        "ROWS_ADDRESS",
        "GAMEPLAY_OPTIONS_BUILD",
        "page rows address",
        7,
    ),
    place(
        "SLOT_ADDRESS",
        "GAMEPLAY_OPTIONS_BUILD",
        "page stack address",
        4,
    ),
    place(
        "IN_GAME_CHECK",
        "PAUSE_MENU_MAKE",
        "in-game options check",
        7,
    ),
    place(
        "IN_GAME_OPTIONS_CALL",
        "PAUSE_MENU_MAKE",
        "in-game options call",
        5,
    ),
    place(
        "SERVER_CHECK",
        "GAMEPLAY_OPTIONS_BUILD",
        "gameplay page server check",
        7,
    ),
    place(
        "MULTIPLAYER_SLOT_CALL",
        "GAMEPLAY_OPTIONS_BUILD",
        "multiplayer slot call",
        5,
    ),
    place(
        "WIDGET_SET_ENABLED",
        "WIDGET_SET_ENABLED",
        "widget set enabled",
        0,
    ),
    place(
        "DISPLAY_FIT_CALL",
        "DISPLAY_OPTIONS_BUILD",
        "display page fit call",
        5,
    ),
    place(
        "DISPLAY_ROWS_ADDRESS",
        "DISPLAY_OPTIONS_BUILD",
        "display page rows address",
        7,
    ),
    place(
        "DISPLAY_SLOT_ADDRESS",
        "DISPLAY_OPTIONS_BUILD",
        "display page stack address",
        4,
    ),
    place("PAGE_FIT", "PAGE_FIT", "page fit", 0),
    place("ROW_PUSH", "ROW_PUSH", "row push", 0),
    place("STACK_ADD", "STACK_ADD", "stack add", 0),
    place("ROW_RELEASE", "ROW_RELEASE", "row release", 0),
    place("GAME_ALLOC", "GAME_ALLOC", "game allocator", 0),
    place("ROW_SIZE", "ON_OFF_FACTORY", "On/Off row size", 5),
    place(
        "ON_OFF_CONSTRUCTOR",
        "ON_OFF_CONSTRUCTOR",
        "On/Off constructor",
        0,
    ),
    place(
        "CALLBACK_STORAGE",
        "ON_OFF_CONSTRUCTOR",
        "On/Off callback storage",
        4,
    ),
    place(
        "CALLBACK_POINTER",
        "ON_OFF_CONSTRUCTOR",
        "On/Off callback pointer",
        4,
    ),
    place("ON_OFF_MAKER", "ON_OFF_MAKER", "On/Off maker", 0),
    place("ON_OFF_REFRESH", "ON_OFF_REFRESH", "On/Off refresh", 0),
    place("ON_OFF_SET_LOOK", "ON_OFF_SET_LOOK", "On/Off set look", 0),
    place(
        "DROPDOWN_CAPTION_SELECT",
        "DROPDOWN_CAPTION_SELECT",
        "OptionsItemDropDown caption select",
        0,
    ),
    place(
        "DROPDOWN_CONSTRUCTOR",
        "DROPDOWN_CONSTRUCTOR",
        "OptionsItemDropDown constructor",
        0,
    ),
    place(
        "DROPDOWN_MAKER",
        "DROPDOWN_MAKER",
        "OptionsItemDropDown maker",
        0,
    ),
    place(
        "DROPDOWN_ADD_ITEM",
        "DROPDOWN_ADD_ITEM",
        "OptionsItemDropDown add item",
        0,
    ),
    place(
        "MAIN_MENU_UPDATE",
        "MAIN_MENU_UPDATE",
        "main menu update",
        0,
    ),
    place(
        "POPUP_MANAGER_READ",
        "MAIN_MENU_UPDATE",
        "PopUpManager instance read",
        7,
    ),
    place("OK_POPUP", "OK_POPUP", "OK popup", 0),
    place("YES_NO_POPUP", "YES_NO_POPUP", "Yes/No popup", 0),
    place(
        "PLAY_STATE_UPDATE",
        "PLAY_STATE_UPDATE",
        "PlayState update",
        0,
    ),
    place(
        "ALERT_MANAGER_READ",
        "HANG_CHECK",
        "InGameGuiManager instance read",
        7,
    ),
    place("ALERT_TEXT", "ALERT_TEXT", "alert text", 0),
    place("PLAY_STATE_START", "PLAY_STATE_START", "PlayState start", 0),
    place(
        "PLAY_STATE_LIFTED",
        "PLAY_STATE_LIFTED",
        "PlayState lifted",
        0,
    ),
    place("PLAY_STATE_GUI", "PLAY_STATE_GUI", "PlayState GUI step", 0),
    place("WIDGET_FIND", "WIDGET_FIND", "widget find", 0),
    place("WIDGET_CREATE", "WIDGET_CREATE", "widget create", 0),
    place(
        "WIDGET_BASE_CREATE",
        "WIDGET_BASE_CREATE",
        "widget base create",
        0,
    ),
    place(
        "WIDGET_KEY_FOCUS",
        "WIDGET_KEY_FOCUS",
        "widget key focus",
        0,
    ),
    place(
        "WIDGET_MOUSE_FOCUS",
        "WIDGET_MOUSE_FOCUS",
        "widget mouse focus",
        0,
    ),
    place(
        "CAPTION_WITH_REPLACING",
        "CAPTION_WITH_REPLACING",
        "caption with replacing",
        0,
    ),
    place(
        "TEXTBOX_SET_VISIBLE",
        "TEXTBOX_SET_VISIBLE",
        "TextBox set visible",
        0,
    ),
    place(
        "TEXTBOX_SET_FONT",
        "TEXTBOX_SET_FONT",
        "TextBox set font",
        0,
    ),
    place(
        "TEXTBOX_SET_TEXT_ALIGN",
        "TEXTBOX_SET_TEXT_ALIGN",
        "TextBox set text align",
        0,
    ),
    place(
        "TEXTBOX_SET_COLOUR",
        "TEXTBOX_SET_COLOUR",
        "TextBox set colour",
        0,
    ),
    place(
        "TEXTBOX_SET_SHADOW_COLOUR",
        "TEXTBOX_SET_SHADOW_COLOUR",
        "TextBox set shadow colour",
        0,
    ),
    place(
        "TEXTBOX_SET_SHADOW",
        "TEXTBOX_SET_SHADOW",
        "TextBox set shadow",
        0,
    ),
    place(
        "WIDGET_SET_COLOUR",
        "WIDGET_SET_COLOUR",
        "widget set colour",
        0,
    ),
    place(
        "WIDGET_SET_ALPHA",
        "WIDGET_SET_ALPHA",
        "widget set alpha",
        0,
    ),
    place(
        "WIDGET_SET_COORD",
        "WIDGET_SET_COORD",
        "widget set coord",
        0,
    ),
    place(
        "TEXTBOX_TEXT_SIZE",
        "TEXTBOX_TEXT_SIZE",
        "TextBox text size",
        0,
    ),
    place(
        "EMPTY_ENTRY_TEST",
        "ITEMS_FOR_CATEGORY",
        "category test before the Empty entry",
        14,
    ),
    place(
        "ITEM_LOADER_CALL",
        "CUSTOMIZATION_INIT",
        "item loader call",
        5,
    ),
    place("ITEM_LOADER", "ITEM_LOADER", "item loader", 0),
    place("ITEM_INSERT", "ITEM_INSERT", "item insert", 0),
    place(
        "POINTER_VECTOR_GROW",
        "POINTER_VECTOR_GROW",
        "pointer vector growth",
        0,
    ),
    place(
        "INTEGRITY_CHECK_CALL",
        "CUSTOMIZATION_SANITIZE",
        "integrity check call",
        5,
    ),
    place("ITEM_INTEGRITY", "ITEM_INTEGRITY", "integrity check", 0),
    place(
        "CONTENT_REGISTER_CALL",
        "DIRECTORY_SETUP",
        "content register call",
        5,
    ),
    place(
        "CONTENT_REGISTER",
        "CONTENT_REGISTER",
        "content register",
        0,
    ),
    place(
        "TILE_DRAW_DELEGATE",
        "TILE_DRAW_SETUP",
        "tile draw delegate",
        7,
    ),
    place("TILE_DRAW", "TILE_DRAW", "tile draw", 0),
    place("IMAGE_BOX_CAST", "IMAGE_BOX_CAST", "ImageBox cast", 0),
    place(
        "TILE_WIDGET_FIND",
        "TILE_WIDGET_FIND",
        "tile widget find",
        0,
    ),
    place(
        "IMAGE_BOX_SET_ITEM_NAME",
        "IMAGE_BOX_SET_ITEM_NAME",
        "ImageBox set item name",
        0,
    ),
    place(
        "IMAGE_BOX_SET_TEXTURE",
        "IMAGE_BOX_SET_TEXTURE",
        "ImageBox set texture",
        0,
    ),
    place(
        "TILE_PICK_DELEGATE",
        "TILE_DRAW_SETUP",
        "tile pick delegate",
        7,
    ),
    place("TILE_PICK", "TILE_PICK", "tile pick", 0),
    place("ITEM_BOX_REDRAW", "ITEM_BOX_REDRAW", "item box redraw", 0),
    place("BUTTON_CAST", "BUTTON_CAST", "button cast", 0),
    place(
        "BUTTON_SET_STATE_SELECTED",
        "BUTTON_SET_STATE_SELECTED",
        "button set state selected",
        0,
    ),
    place(
        "SKIN_SET_TEXTURE_NAME",
        "SKIN_SET_TEXTURE_NAME",
        "skin set texture name",
        0,
    ),
    place("TEXTURE_SIZE", "TEXTURE_SIZE", "texture size", 0),
    place(
        "CHARACTER_SAVE_CALL",
        "CHARACTER_SAVE",
        "character save serialize call",
        5,
    ),
    place(
        "CHARACTER_SERIALIZE",
        "CHARACTER_SERIALIZE",
        "character serialize",
        0,
    ),
    place(
        "CHARACTER_LOAD_CALL",
        "CHARACTER_LOAD",
        "character load deserialize call",
        5,
    ),
    place(
        "CHARACTER_DESERIALIZE",
        "CHARACTER_DESERIALIZE",
        "character deserialize",
        0,
    ),
    place(
        "JOIN_PACKET_CALL",
        "JOIN_PACKET",
        "join packet serialize call",
        5,
    ),
    place(
        "CHARACTER_CHANGE_SEND_CALL",
        "CHARACTER_CHANGE_SEND",
        "character change serialize call",
        5,
    ),
    place(
        "PLAYER_SERIALIZE_CALL",
        "PLAYER_SERIALIZE",
        "player serialize call",
        5,
    ),
    place(
        "HOST_CHARACTER_CHANGE_CALL",
        "HOST_CHARACTER_CHANGE",
        "host character change deserialize call",
        5,
    ),
    place(
        "PLAYER_DESERIALIZE_CALL",
        "PLAYER_DESERIALIZE",
        "player deserialize call",
        5,
    ),
    place(
        "HOST_JOIN_CALL",
        "HOST_JOIN",
        "host join deserialize call",
        5,
    ),
    place(
        "PLAYER_MANAGER_TICK_CALL",
        "WORLD_UPDATE",
        "player manager tick call",
        5,
    ),
    place(
        "PLAYER_MANAGER_TICK",
        "PLAYER_MANAGER_TICK",
        "player manager tick",
        0,
    ),
    place(
        "WORLD_EDITOR_CENTRE_CALL",
        "WORLD_EDITOR_UPDATE",
        "world editor centre call",
        5,
    ),
    place(
        "WORLD_EDITOR_READ",
        "WORLD_EDITOR_UPDATE",
        "world editor instance read",
        7,
    ),
    place(
        "SURFACE_SET_CENTRE",
        "SURFACE_SET_CENTRE",
        "surface set centre",
        0,
    ),
    place("SURFACE_FINISH", "SURFACE_FINISH", "surface finish", 0),
    place(
        "WORLD_EDITOR_OPEN",
        "WORLD_EDITOR_OPEN",
        "world editor open",
        0,
    ),
    place("GROUND_WINDOW", "GROUND_WINDOW", "ground window", 0),
    place("ASSETS_WINDOW", "ASSETS_WINDOW", "assets window", 0),
    place(
        "WORLD_SIZE_CHECKS",
        "WORLD_DATA_LOAD",
        "world size checks",
        42,
    ),
    place(
        "WORLD_SETTINGS_MODE_READ",
        "WORLD_SETTINGS_BUILD",
        "world settings mode read",
        6,
    ),
    place(
        "WORLD_SETTINGS_DONE",
        "WORLD_SETTINGS_BUILD",
        "world settings done",
        8,
    ),
    place(
        "GROUND_REGIONS_LOAD",
        "GROUND_WINDOW",
        "ground regions load",
        8,
    ),
    place("GROUND_LIST_STORE", "GROUND_WINDOW", "ground list store", 8),
    place("GROUND_LIST_SORT", "GROUND_WINDOW", "ground list sort", 16),
    place("GROUND_LIST_WALK", "GROUND_WINDOW", "ground list walk", 8),
    place(
        "GROUND_LIST_RELEASE",
        "GROUND_WINDOW",
        "ground list release",
        7,
    ),
    place("ASSETS_RADII_READ", "ASSETS_WINDOW", "assets radii read", 8),
    place("ASSETS_CELLS_READ", "ASSETS_WINDOW", "assets cells read", 8),
    place(
        "SURFACE_WINDOWS_ASSETS_CALL",
        "SURFACE_WINDOWS",
        "surface windows assets call",
        5,
    ),
    place(
        "SURFACE_CENTRE_NOW_ASSETS_CALL",
        "SURFACE_CENTRE_NOW",
        "surface centre now assets call",
        5,
    ),
    place(
        "NEW_WORLD_LAST_BUTTON_CALL",
        "NEW_WORLD_WINDOW",
        "new world last button call",
        5,
    ),
    place(
        "NEW_WORLD_BUTTON",
        "NEW_WORLD_BUTTON",
        "new world button",
        0,
    ),
    place(
        "NEW_WORLD_BUTTONS_GROW",
        "NEW_WORLD_BUTTONS_GROW",
        "new world buttons grow",
        0,
    ),
    place("WIDGET_CLIENT", "WIDGET_CLIENT", "widget client", 0),
    place(
        "NEW_WORLD_CLICK_CALL",
        "NEW_WORLD_CLICK",
        "new world click call",
        5,
    ),
    place(
        "NEW_WORLD_PROMPT_CALL",
        "NEW_WORLD_PROMPT",
        "new world prompt call",
        5,
    ),
    place("NEW_WORLD", "NEW_WORLD", "new world", 0),
    place("WORLD_RESET", "WORLD_RESET", "world reset", 0),
    place(
        "EDIT_BOX_GET_CAPTION",
        "EDIT_BOX_GET_CAPTION",
        "EditBox get caption",
        0,
    ),
    place(
        "EDITOR_REDO_ADD_CALL",
        "EDITOR_TOOLBAR",
        "editor redo add call",
        5,
    ),
    place("TOOLBAR_ADD", "TOOLBAR_ADD", "editor toolbar add", 0),
    place(
        "TOOLBAR_BUTTON",
        "TOOLBAR_BUTTON",
        "editor toolbar button",
        0,
    ),
    place("STRING_ASSIGN", "STRING_ASSIGN", "string assign", 0),
    place("EDITOR_SAVE", "EDITOR_SAVE", "editor save", 0),
    place("DATA_FREE", "DATA_FREE", "data free", 0),
    place(
        "EDITOR_OPEN_EDITOR_READ",
        "EDITOR_OPEN_CHECKED",
        "editor open editor read",
        7,
    ),
    place(
        "MOD_FOLDER_DIRECTORIES_READ",
        "MOD_FOLDER_REGISTER",
        "mod folder directories read",
        7,
    ),
    place("LAST_OPEN_SET", "LAST_OPEN_SET", "editor last open set", 0),
    place(
        "EDITOR_OPEN_CONTENT_READ",
        "EDITOR_OPEN_CHECKED",
        "editor open content read",
        7,
    ),
    place("CONTENT_BY_PATH", "CONTENT_BY_PATH", "content by path", 0),
    place("CONTENT_ID", "CONTENT_ID", "content id", 0),
    place(
        "WORLD_BUILDER_NEXT",
        "WORLD_BUILDER_NEXT",
        "world builder next state",
        0,
    ),
    place(
        "PLAY_STATE_NEXT",
        "PLAY_STATE_NEXT",
        "play state next state",
        0,
    ),
    place(
        "TILE_EDITOR_NEXT",
        "TILE_EDITOR_NEXT",
        "tile editor next state",
        0,
    ),
    place("START_FILL", "START_FILL", "start fill", 0),
    place(
        "CHARACTER_BINDINGS_TABLE",
        "CHARACTER_BINDINGS_REGISTER",
        "character bindings table",
        7,
    ),
    place(
        "WORLD_BINDINGS_TABLE",
        "WORLD_BINDINGS_REGISTER",
        "world bindings table",
        7,
    ),
    place(
        "WORLD_METHODS_BINDINGS_TABLE",
        "WORLD_BINDINGS_REGISTER",
        "world methods bindings table",
        7,
    ),
    place(
        "PHYSICS_BINDINGS_TABLE",
        "PHYSICS_BINDINGS_REGISTER",
        "physics bindings table",
        7,
    ),
    place(
        "AUTO_OPEN_BROWSER_CALL",
        "AUTO_OPEN",
        "editor auto open browser call",
        5,
    ),
    place("BROWSER_SHOW", "BROWSER_SHOW", "editor browser show", 0),
    place(
        "NODE_CULLING_ID_READ",
        "NODE_ENTITY_TYPE_DESTROY",
        "node culling id read",
        6,
    ),
    place(
        "NODE_CULLING_REGISTRY_READ",
        "NODE_ENTITY_TYPE_DESTROY",
        "node culling registry read",
        7,
    ),
    place(
        "ENTITY_COMPONENT",
        "ENTITY_COMPONENT",
        "entity component lookup",
        0,
    ),
    place(
        "TILE_EDITOR_LOAD",
        "TILE_EDITOR_LOAD",
        "tile editor state load",
        0,
    ),
    place(
        "TILE_EDITOR_CONSTRUCT",
        "TILE_EDITOR_CONSTRUCT",
        "tile editor constructor",
        0,
    ),
    place(
        "NEW_TILE_FIRST_BUTTON_CALL",
        "NEW_TILE_WINDOW",
        "new tile first button call",
        5,
    ),
    place(
        "NEW_TILE_SECOND_BUTTON_CALL",
        "NEW_TILE_WINDOW",
        "new tile second button call",
        5,
    ),
    place(
        "NEW_TILE_THIRD_BUTTON_CALL",
        "NEW_TILE_WINDOW",
        "new tile third button call",
        5,
    ),
    place(
        "NEW_TILE_FOURTH_BUTTON_CALL",
        "NEW_TILE_WINDOW",
        "new tile fourth button call",
        5,
    ),
    place(
        "NEW_TILE_LAST_BUTTON_CALL",
        "NEW_TILE_WINDOW",
        "new tile last button call",
        5,
    ),
    place("NEW_TILE_BUTTON", "NEW_TILE_BUTTON", "new tile button", 0),
    place(
        "NEW_TILE_CLICK_CALL",
        "NEW_TILE_CLICK",
        "new tile click call",
        5,
    ),
    place(
        "NEW_TILE_REQUEST",
        "NEW_TILE_REQUEST",
        "new tile request",
        0,
    ),
    place(
        "NEW_TILE_SHOWN_WITH",
        "NEW_TILE_SHOWN_WITH",
        "new tile shown with",
        0,
    ),
    place(
        "TILE_TOOLBAR_LAST_ADD_CALL",
        "TILE_EDITOR_GUI",
        "tile toolbar last add call",
        5,
    ),
    place(
        "TILE_SAVE_MENU_CHECK_CALL",
        "TILE_SAVE_MENU",
        "tile save menu check call",
        0,
    ),
    place("TILE_SAVE_CHECK", "TILE_SAVE_CHECK", "tile save check", 0),
    place(
        "TILE_SAVE_THEN_CALL",
        "TILE_SAVE_THEN",
        "tile save then call",
        0,
    ),
    place("TILE_SAVE", "TILE_SAVE", "tile save", 0),
    place("TILE_SAVE_AS", "TILE_SAVE_AS", "tile save as", 0),
    place("TILE_SAVE_KEPT", "TILE_SAVE_KEPT", "tile save kept", 0),
    place("TILE_PATH", "TILE_PATH", "tile path", 0),
    // Where each size window's build stores the window in its editor: the World Builder's instance, the TileEditor's
    // GUI.
    place(
        "NEW_WORLD_WINDOW_STORE",
        "EDITOR_WINDOWS",
        "new world window store",
        7,
    ),
    place(
        "NEW_TILE_WINDOW_STORE",
        "TILE_EDITOR_GUI",
        "new tile window store",
        4,
    ),
    place(
        "CHARACTER_MENU_UPDATE",
        "CHARACTER_MENU_UPDATE",
        "character menu update",
        0,
    ),
    place(
        "GENDER_GROUP_SELECT",
        "GENDER_GROUP_SELECT",
        "gender group select",
        0,
    ),
    place(
        "DESCRIPTIONS_LOAD_CALL",
        "DESCRIPTIONS_INIT",
        "descriptions load call",
        5,
    ),
    place(
        "DESCRIPTIONS_SECOND_LOAD_CALL",
        "DESCRIPTIONS_INIT",
        "descriptions second load call",
        5,
    ),
    place(
        "DESCRIPTIONS_RELOAD_CALL",
        "DESCRIPTIONS_RELOAD",
        "descriptions reload call",
        5,
    ),
    place(
        "DESCRIPTIONS_SECOND_RELOAD_CALL",
        "DESCRIPTIONS_RELOAD",
        "descriptions second reload call",
        5,
    ),
    place(
        "DESCRIPTIONS_LOAD",
        "DESCRIPTIONS_LOAD",
        "descriptions load",
        0,
    ),
    place(
        "DESCRIPTION_INSERT",
        "DESCRIPTION_INSERT",
        "description insert",
        0,
    ),
    place("STRING_COPY", "STRING_COPY", "string copy", 0),
    place(
        "STRING_MOVE_ASSIGN",
        "STRING_MOVE_ASSIGN",
        "string move assign",
        0,
    ),
    place("STRING_DESTROY", "STRING_DESTROY", "string destroy", 0),
    place(
        "CHARACTER_PART_LOAD_CALL",
        "CHARACTER_PART_LOAD_ADD",
        "character part load call",
        5,
    ),
    place(
        "CHARACTER_PART_LOAD_BY_ID_CALL",
        "CHARACTER_PART_LOAD_BY_ID",
        "character part load by id call",
        5,
    ),
    place(
        "CHARACTER_PART_LOAD",
        "CHARACTER_PART_LOAD",
        "character part load",
        0,
    ),
];

/// The function whose RIP-relative reads point at the tick counters, and those reads' offsets in it.
pub const TICK_READER: &str = "GAME_TICK";
pub const TICK_READS: [u32; 2] = [0x2be, 0xf5d];
pub const TICK_COUNTERS_KNOWN: &str = "tick counters";

const fn place(
    ident: &'static str,
    function: &'static str,
    known: &'static str,
    len: u32,
) -> SpecPlace {
    SpecPlace {
        ident,
        function,
        known,
        len,
    }
}
