//! Native Minecraft 1.12.2 gameplay runtime core.
//!
//! This crate is the Rust/Horizon-native game logic layer for the 1.12.2
//! profile. It never starts or talks to a JVM: every table comes from the
//! player's own client.jar through `hzr-export-legacy`, and the runtime keeps
//! the 1.12.2 numeric id/metadata state model, Java RNG, chunk storage, world
//! generation, inventory, player physics and block interactions here.

pub mod anvil;
pub mod containers;
pub mod enchant;
pub mod entities;
pub mod explosion;
pub mod game;
pub mod inventory;
pub mod java_random;
pub mod loot;
pub mod models;
pub mod nbt;
pub mod player;
pub mod projectiles;
pub mod potion;
pub mod recipes;
pub mod redstone;
pub mod registry;
pub mod repair;
pub mod save;
pub mod session;
pub mod software;
pub mod structures;
pub mod villager;
pub mod world;
pub mod worldgen;
