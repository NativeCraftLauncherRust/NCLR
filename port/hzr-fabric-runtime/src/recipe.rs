//! Recipe serializers, recipe types and the Fabric recipe extension points.
//! Serializers are descriptors: the codec pair is retained, never executed
//! against a live registry.
use super::*;
use game::at;

const SERIALIZER: &str = "net/minecraft/world/item/crafting/RecipeSerializer";
const TYPE: &str = "net/minecraft/world/item/crafting/RecipeType";
const BOOK_CATEGORY: &str = "net/minecraft/world/item/crafting/RecipeBookCategory";
const BOOK_CATEGORIES: &str = "net/minecraft/world/item/crafting/RecipeBookCategories";
const CRAFTING_CATEGORY: &str = "net/minecraft/world/item/crafting/CraftingBookCategory";
const COOKING_CATEGORY: &str = "net/minecraft/world/item/crafting/CookingBookCategory";
const SYNC: &str = "net/fabricmc/fabric/api/recipe/v1/sync/RecipeSynchronization";
const CUSTOM_SERIALIZER: &str =
    "net/fabricmc/fabric/api/recipe/v1/ingredient/CustomIngredientSerializer";
const CUSTOM_INGREDIENT: &str = "net/fabricmc/fabric/api/recipe/v1/ingredient/CustomIngredient";
const INGREDIENT: &str = "net/minecraft/world/item/crafting/Ingredient";
const SLOT_DISPLAY: &str = "net/minecraft/world/item/crafting/display/SlotDisplay";
const RECIPE: &str = "net/minecraft/world/item/crafting/Recipe";
const RECIPE_HOLDER: &str = "net/minecraft/world/item/crafting/RecipeHolder";
const RECIPE_MANAGER: &str = "net/minecraft/world/item/crafting/RecipeManager";
const RECIPE_ACCESS: &str = "net/fabricmc/fabric/api/recipe/v1/FabricRecipeAccess";
const FABRIC_MANAGER: &str = "net/fabricmc/fabric/api/recipe/v1/FabricRecipeManager";
const ID: &str = "net/minecraft/resources/Identifier";
const CODEC: &str = "com/mojang/serialization/Codec";
const MAP_CODEC: &str = "com/mojang/serialization/MapCodec";
const STREAM_CODEC: &str = "net/minecraft/network/codec/StreamCodec";
const REGISTRY: &str = "net/minecraft/core/Registry";

fn id(vm: &mut Vm, name: &str) -> Result<Value> {
    let full = if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    vm.intern(ID, &full)
}
fn named(vm: &mut Vm, class: &str, name: &str) -> Result<Value> {
    let full = if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    let v = vm.intern(class, &full)?;
    if vm.obj(v)?.get("#id").is_none() {
        let ident = vm.intern(ID, &full)?;
        vm.set(v, "#id", ident)?;
    }
    Ok(v)
}
fn enum_value(vm: &mut Vm, class: &str, name: &str, ordinal: usize) -> Result<Value> {
    let v = vm.intern(class, name)?;
    if vm.obj(v)?.get("#name").is_none() {
        let text = vm.string(name)?;
        vm.set(v, "#name", text)?;
        vm.set(v, "#ordinal", I(ordinal as i32))?;
    }
    Ok(v)
}
fn ingredient_add(vm: &mut Vm, arg: Value, stacks: &mut Vec<Value>, tag: &mut Option<Value>) -> Result<()> {
    let kind = vm.kind(arg)?.to_owned();
    if kind == "net/minecraft/world/item/ItemStack" {
        stacks.push(arg);
    } else if kind == "net/minecraft/tags/TagKey" {
        *tag = Some(arg);
    } else if kind == "net/minecraft/world/item/crafting/Ingredient" {
        if let Some(t) = vm.obj(arg)?.get("#tag") {
            *tag = Some(t);
        }
        if let Some(list) = vm.obj(arg)?.get("#stacks") {
            stacks.extend(vm.obj(list)?.elements.clone());
        }
    } else if kind.starts_with("[L")
        || kind == "java/util/List"
        || kind == "java/util/Collection"
        || kind == "java/util/stream/Stream"
    {
        for e in vm.obj(arg)?.elements.clone() {
            ingredient_add(vm, e, stacks, tag)?;
        }
    } else if kind == "java/util/Optional" {
        if let Some(v) = vm.obj(arg)?.get("#some") {
            ingredient_add(vm, v, stacks, tag)?;
        }
    } else {
        let item = if let Some(inner) = vm.obj(arg)?.get("#value") {
            inner
        } else {
            arg
        };
        stacks.push(game::stack_from_item(vm, item, 1)?);
    }
    Ok(())
}
fn stack_item_id(vm: &Vm, stack: Value) -> String {
    let item = vm.obj(stack).ok().and_then(|o| o.get("#item")).unwrap_or(Null);
    if let Ok(o) = vm.obj(item) {
        if let Some(id) = o.get("#id") {
            if let Ok(s) = vm.text(id) {
                return s.to_owned();
            }
        }
    }
    vm.text(item).map(str::to_owned).unwrap_or_default()
}
fn tag_contains(vm: &Vm, tags: Value, tag_id: &str) -> bool {
    let Ok(o) = vm.obj(tags) else { return false };
    if o.class.contains("Map") {
        for pair in o.elements.chunks(2) {
            if let Some(k) = pair.first() {
                if vm.text(*k).ok() == Some(tag_id) {
                    return true;
                }
            }
        }
    } else {
        for e in &o.elements {
            if vm.text(*e).ok() == Some(tag_id) {
                return true;
            }
            if let Ok(eo) = vm.obj(*e) {
                if let Some(id) = eo.get("#id") {
                    if vm.text(id).ok() == Some(tag_id) {
                        return true;
                    }
                }
            }
        }
    }
    false
}
fn ingredient_matches(h: &Host, vm: &Vm, o: Value, stack: Value) -> Result<bool> {
    let item_id = stack_item_id(vm, stack);
    if let Some(tag) = vm.obj(o)?.get("#tag") {
        let tag_id = vm.obj(tag)?.get("#id").and_then(|v| vm.text(v).ok()).map(str::to_owned).unwrap_or_default();
        if h.item_tags.get(&tag_id).is_some_and(|set| set.contains(&item_id)) {
            return Ok(true);
        }
        let item = vm.obj(stack)?.get("#item").unwrap_or(Null);
        if let Some(tags) = vm.obj(item)?.get("#tags") {
            if tag_contains(vm, tags, &tag_id) {
                return Ok(true);
            }
        }
    }
    if let Some(stacks) = vm.obj(o)?.get("#stacks") {
        let item = vm.obj(stack)?.get("#item").unwrap_or(Null);
        for s in &vm.obj(stacks)?.elements {
            if vm.obj(*s)?.get("#item") == Some(item) {
                return Ok(true);
            }
        }
    }
    if let Some(items) = vm.obj(o)?.get("#items") {
        let item_id = stack_item_id(vm, stack);
        for item in &vm.obj(items)?.elements {
            if stack_item_id(vm, *item) == item_id || vm.text(*item).ok() == Some(item_id.as_str()) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
fn recipe_holder(vm: &mut Vm, value: Value, index: usize) -> Result<Value> {
    if vm.kind(value).ok() == Some(RECIPE_HOLDER) {
        return Ok(value);
    }
    let holder = vm.alloc(RECIPE_HOLDER)?;
    let id = vm
        .obj(value)?
        .get("#id")
        .or_else(|| vm.obj(value).ok().and_then(|obj| obj.get("id")))
        .unwrap_or(vm.intern(ID, &format!("nclr:recipe/{index}"))?);
    vm.set(holder, "#id", id)?;
    vm.set(holder, "#value", value)?;
    Ok(holder)
}
fn recipe_holder_value(vm: &Vm, holder: Value) -> Value {
    vm.obj(holder)
        .ok()
        .and_then(|obj| obj.get("#value"))
        .unwrap_or(holder)
}
fn recipe_type_matches(vm: &Vm, recipe: Value, recipe_type: Value) -> bool {
    if recipe_type == Null {
        return true;
    }
    let Some(actual) = vm
        .obj(recipe)
        .ok()
        .and_then(|obj| obj.get("#type").or_else(|| obj.get("type")))
    else {
        return false;
    };
    actual == recipe_type
        || vm
            .text(actual)
            .ok()
            .zip(vm.text(recipe_type).ok())
            .is_some_and(|(left, right)| left == right)
}
fn recipe_matches(
    h: &mut Host,
    vm: &mut Vm,
    recipe: Value,
    input: Value,
    level: Value,
) -> Result<bool> {
    if input == Null {
        return Ok(false);
    }
    let result = vm.call(
        h,
        recipe,
        &Method::new(
            RECIPE,
            "matches",
            "(Lnet/minecraft/world/item/crafting/RecipeInput;Lnet/minecraft/world/level/Level;)Z",
        ),
        &[input, level],
    )?;
    Ok(result.boolean()?)
}
fn recipe_holders_of_type(h: &Host, vm: &Vm, recipe_type: Value) -> Vec<Value> {
    h.recipes
        .iter()
        .copied()
        .filter(|holder| recipe_type_matches(vm, recipe_holder_value(vm, *holder), recipe_type))
        .collect()
}

pub(super) fn field(vm: &mut Vm, m: &Method) -> Result<Option<Value>> {
    let v = match (m.owner.as_str(), m.name.as_str()) {
        (TYPE, _) => named(vm, TYPE, &m.name.to_ascii_lowercase())?,
        (BOOK_CATEGORIES, _) => named(vm, BOOK_CATEGORY, &m.name.to_ascii_lowercase())?,
        (CRAFTING_CATEGORY, "CODEC") => vm.intern(CODEC, "CRAFTING_BOOK_CATEGORY")?,
        (CRAFTING_CATEGORY, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "CRAFTING_BOOK_CATEGORY")?,
        (CRAFTING_CATEGORY, "BY_ID") => {
            vm.intern("java/util/function/IntFunction", "CRAFTING_BOOK_CATEGORY")?
        }
        (CRAFTING_CATEGORY, _) => {
            let names = ["BUILDING", "REDSTONE", "EQUIPMENT", "MISC"];
            let ordinal = names.iter().position(|x| *x == m.name).unwrap_or(0);
            enum_value(vm, CRAFTING_CATEGORY, &m.name, ordinal)?
        }
        (COOKING_CATEGORY, "CODEC") => vm.intern(CODEC, "COOKING_BOOK_CATEGORY")?,
        (COOKING_CATEGORY, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "COOKING_BOOK_CATEGORY")?,
        (COOKING_CATEGORY, _) => {
            let names = ["FOOD", "BLOCKS", "MISC"];
            let ordinal = names.iter().position(|x| *x == m.name).unwrap_or(0);
            enum_value(vm, COOKING_CATEGORY, &m.name, ordinal)?
        }
        (SYNC, "RECIPE_SYNC_EVENT_PHASE") => vm.intern(ID, "fabric:recipe_sync")?,
        (SERIALIZER, "CODEC") => vm.intern(CODEC, "RECIPE_SERIALIZER")?,
        (SERIALIZER, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "RECIPE_SERIALIZER")?,
        (RECIPE, "CODEC") => vm.intern(CODEC, "RECIPE")?,
        (RECIPE, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "RECIPE")?,
        (RECIPE, "CONDITIONAL_CODEC") => vm.intern(CODEC, "RECIPE_CONDITIONAL")?,
        _ => return Ok(None),
    };
    Ok(Some(v))
}
pub(super) fn binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let n = m.name.as_str();
    let v = match (c, n, a) {
        (SERIALIZER, "<init>", [codec, stream]) => {
            vm.set(o, "#codec", *codec)?;
            vm.set(o, "#streamCodec", *stream)?;
            Void
        }
        (SERIALIZER, "codec", []) => at(vm, o, "#codec")?,
        (SERIALIZER, "streamCodec", []) => at(vm, o, "#streamCodec")?,
        (TYPE, "register", [name]) => {
            let __t1 = vm.text(*name)?.to_owned();
            named(vm, TYPE, &__t1)?
        },
        (TYPE, "toString", []) => {
            let __t2 = vm.text(o)?.to_owned();
            vm.string(&__t2)?
        },
        (BOOK_CATEGORY, "<init>", []) => Void,
        (BOOK_CATEGORY, "getSerializedName", []) => {
            let __t3 = vm.text(o)?.to_owned();
            vm.string(&__t3)?
        },
        (BOOK_CATEGORIES, "bootstrap", [_]) => {
            named(vm, BOOK_CATEGORY, "crafting_building_blocks")?
        }
        (CRAFTING_CATEGORY, "getSerializedName", []) => {
            vm.string(&vm.text(o)?.to_ascii_lowercase())?
        }
        (COOKING_CATEGORY, "getSerializedName", []) => {
            vm.string(&vm.text(o)?.to_ascii_lowercase())?
        }
        (SYNC, "synchronizeRecipeSerializer", [_]) => Void,
        (CUSTOM_SERIALIZER, "register", [serializer]) => {
            let ident = vm.call(
                h,
                *serializer,
                &Method::new(
                    CUSTOM_SERIALIZER,
                    "getIdentifier",
                    "()Lnet/minecraft/resources/Identifier;",
                ),
                &[],
            )?;
            let key = vm.text(ident)?.to_owned();
            if !h.owns_id(&key) {
                return Err("foreign ingredient serializer".into());
            }
            if h.game.registered.len() >= 4096 {
                return Err("registry limit".into());
            }
            h.game
                .registered
                .insert(format!("CUSTOM_INGREDIENT_SERIALIZER/{key}"), *serializer);
            Void
        }
        (CUSTOM_SERIALIZER, "get", [ident]) => {
            let key = vm.text(*ident)?.to_owned();
            h.game
                .registered
                .get(&format!("CUSTOM_INGREDIENT_SERIALIZER/{key}"))
                .copied()
                .unwrap_or(Null)
        }
        (CUSTOM_SERIALIZER, "getIdentifier", []) => {
            if let Some(id) = vm.obj(o)?.get("#id") {
                id
            } else {
                let __t = vm.text(o)?.to_owned();
                id(vm, &__t)?
            }
        }
        (CUSTOM_SERIALIZER, "getCodec", []) => {
            if let Some(codec) = vm.obj(o)?.get("#codec") {
                codec
            } else {
                vm.intern(MAP_CODEC, "CUSTOM_INGREDIENT")?
            }
        }
        (CUSTOM_SERIALIZER, "getStreamCodec", []) => {
            if let Some(codec) = vm.obj(o)?.get("#streamCodec") {
                codec
            } else {
                vm.intern(STREAM_CODEC, "CUSTOM_INGREDIENT")?
            }
        }
        (CUSTOM_INGREDIENT, "toVanilla", []) => vm.intern(INGREDIENT, "custom")?,
        (CUSTOM_INGREDIENT, "display", []) => vm.alloc(SLOT_DISPLAY)?,
        (CUSTOM_INGREDIENT, "test", [stack]) => {
            if let Some(test) = vm.obj(o)?.get("#test") {
                if test != Null {
                    if vm.obj(test)?.lambda.is_some() {
                        let result = vm.apply(h, test, &[*stack])?;
                        return Ok(Some(I(result.boolean()? as i32)));
                    }
                    let kind = vm.kind(test)?.to_owned();
                    if vm.classes.file(&kind).is_some() {
                        let result = vm.call(
                            h,
                            test,
                            &Method::new(&kind, "test", "(Lnet/minecraft/world/item/ItemStack;)Z"),
                            &[*stack],
                        )?;
                        return Ok(Some(I(result.boolean()? as i32)));
                    }
                }
            }
            if vm.obj(o)?.get("#stacks").is_some() || vm.obj(o)?.get("#tag").is_some() {
                I(ingredient_matches(h, vm, o, *stack)? as i32)
            } else if let Some(items) = vm.obj(o)?.get("#items") {
                let item_id = stack_item_id(vm, *stack);
                let mut found = false;
                for item in vm.obj(items)?.elements.clone() {
                    if stack_item_id(vm, item) == item_id || vm.text(item).ok() == Some(item_id.as_str()) {
                        found = true;
                        break;
                    }
                }
                I(found as i32)
            } else {
                I(0)
            }
        }
        (CUSTOM_INGREDIENT, "items", []) => {
            if let Some(items) = vm.obj(o)?.get("#items") {
                items
            } else if let Some(stacks) = vm.obj(o)?.get("#stacks") {
                stacks
            } else {
                vm.sequence("java/util/stream/Stream", &[])?
            }
        }
        (CUSTOM_INGREDIENT, "requiresTesting", []) => I(1),
        (CUSTOM_INGREDIENT, "getSerializer", []) => Null,
        (INGREDIENT, "of", args) => {
            let ing = vm.alloc(INGREDIENT)?;
            let mut stacks = Vec::new();
            let mut tag = None;
            for arg in args {
                ingredient_add(vm, *arg, &mut stacks, &mut tag)?;
            }
            let list = vm.sequence("[Lnet/minecraft/world/item/ItemStack;", &stacks)?;
            vm.set(ing, "#stacks", list)?;
            if let Some(tag) = tag {
                vm.set(ing, "#tag", tag)?;
            }
            ing
        }
        (INGREDIENT, "test", [stack]) => I(ingredient_matches(h, vm, o, *stack)? as i32),
        (INGREDIENT, "isEmpty", []) => {
            let empty = vm.obj(o)?.get("#tag").is_none()
                && vm.obj(o)?.get("#stacks").is_none_or(|list| vm.obj(list).map(|l| l.elements.is_empty()).unwrap_or(true));
            I(empty as i32)
        }
        (INGREDIENT, "getItems", []) => {
            if let Some(list) = vm.obj(o)?.get("#stacks") {
                list
            } else {
                vm.sequence("[Lnet/minecraft/world/item/ItemStack;", &[])?
            }
        }
        (INGREDIENT, "display", []) => {
            let d = vm.alloc(SLOT_DISPLAY)?;
            vm.set(d, "#ingredient", o)?;
            d
        }
        (RECIPE, "getSerializer", []) => {
            if let Some(serializer) = vm.obj(o)?.get("#serializer") {
                serializer
            } else {
                vm.intern(SERIALIZER, "minecraft:crafting_shaped")?
            }
        }
        (RECIPE, "getType", []) => {
            if let Some(recipe_type) = vm.obj(o)?.get("#type") {
                recipe_type
            } else {
                named(vm, TYPE, "crafting")?
            }
        }
        (RECIPE, "getResultItem", _) => {
            if let Some(result) = vm.obj(o)?.get("#result") {
                result
            } else {
                vm.alloc("net/minecraft/world/item/ItemStack")?
            }
        }
        (RECIPE, "getIngredients", []) => {
            if let Some(ingredients) = vm.obj(o)?.get("#ingredients") {
                ingredients
            } else {
                vm.sequence("java/util/List", &[])?
            }
        }
        (RECIPE, "matches", args) => {
            if let Some(matches) = vm.obj(o)?.get("#matches") {
                if matches != Null && vm.obj(matches)?.lambda.is_some() {
                    let result = vm.apply(h, matches, args)?;
                    return Ok(Some(I(result.boolean()? as i32)));
                }
            }
            let Some(ingredients) = vm.obj(o)?.get("#ingredients") else {
                return Ok(Some(I(0)));
            };
            let input = args.first().copied().unwrap_or(Null);
            if input == Null {
                return Ok(Some(I(0)));
            }
            let stacks = if let Some(items) = vm.obj(input)?.get("#items") {
                vm.obj(items)?.elements.clone()
            } else if let Some(stacks) = vm.obj(input)?.get("#stacks") {
                vm.obj(stacks)?.elements.clone()
            } else if vm.kind(input).ok().is_some_and(|kind| kind.starts_with('[') || kind == "java/util/List" || kind == "java/util/Collection") {
                vm.obj(input)?.elements.clone()
            } else {
                Vec::new()
            };
            let ingredients = vm.obj(ingredients)?.elements.clone();
            let mut ok = !ingredients.is_empty() && ingredients.len() <= stacks.len();
            if ok {
                for (index, ingredient) in ingredients.iter().enumerate() {
                    if !ingredient_matches(h, vm, *ingredient, stacks[index])? {
                        ok = false;
                        break;
                    }
                }
            }
            I(ok as i32)
        }
        (RECIPE, "assemble", _) => {
            if let Some(result) = vm.obj(o)?.get("#result") {
                result
            } else {
                vm.alloc("net/minecraft/world/item/ItemStack")?
            }
        }
        (RECIPE, "display", []) => {
            if let Some(display) = vm.obj(o)?.get("#display") {
                display
            } else {
                vm.alloc("net/minecraft/world/item/crafting/display/RecipeDisplay")?
            }
        }
        (RECIPE_HOLDER, "<init>", [id, recipe]) => {
            vm.set(o, "#id", *id)?;
            vm.set(o, "#value", *recipe)?;
            Void
        }
        (RECIPE_HOLDER, "id", []) => at(vm, o, "#id")?,
        (RECIPE_HOLDER, "value", []) => at(vm, o, "#value")?,
        (RECIPE_MANAGER | FABRIC_MANAGER, "replaceRecipes" | "setRecipes", [recipes]) => {
            let kind = vm.kind(*recipes).unwrap_or("").to_owned();
            let items = if kind.starts_with('[')
                || kind.contains("List")
                || kind.contains("Collection")
                || kind.contains("Iterable")
                || kind.contains("Stream")
                || kind.contains("Set")
            {
                vm.obj(*recipes)?.elements.clone()
            } else {
                vec![*recipes]
            };
            if items.len() > 4096 {
                return Err("recipe limit".into());
            }
            let mut stored = Vec::with_capacity(items.len());
            for (index, item) in items.into_iter().enumerate() {
                stored.push(recipe_holder(vm, item, index)?);
            }
            h.recipes = stored;
            Void
        }
        (RECIPE_MANAGER | FABRIC_MANAGER, "getRecipeFor", args) => {
            let recipe_type = args.first().copied().unwrap_or(Null);
            let input = args.get(1).copied().unwrap_or(Null);
            let level = args.get(2).copied().unwrap_or(Null);
            let optional = vm.alloc("java/util/Optional")?;
            for holder in recipe_holders_of_type(h, vm, recipe_type) {
                let recipe = recipe_holder_value(vm, holder);
                if recipe_matches(h, vm, recipe, input, level)? {
                    vm.set(optional, "#some", holder)?;
                    break;
                }
            }
            optional
        }
        (RECIPE_MANAGER | FABRIC_MANAGER, "getAllMatches", args) => {
            let recipe_type = args.first().copied().unwrap_or(Null);
            let input = args.get(1).copied().unwrap_or(Null);
            let level = args.get(2).copied().unwrap_or(Null);
            let mut matches = Vec::new();
            for holder in recipe_holders_of_type(h, vm, recipe_type) {
                let recipe = recipe_holder_value(vm, holder);
                if recipe_matches(h, vm, recipe, input, level)? {
                    matches.push(holder);
                }
            }
            vm.sequence("java/util/stream/Stream", &matches)?
        }
        (RECIPE_MANAGER | FABRIC_MANAGER, "getAllRecipesFor" | "getAllOfType", args) => {
            let recipe_type = args.first().copied().unwrap_or(Null);
            let holders = recipe_holders_of_type(h, vm, recipe_type);
            if m.desc.ends_with("Ljava/util/stream/Stream;") {
                vm.sequence("java/util/stream/Stream", &holders)?
            } else {
                vm.sequence("java/util/List", &holders)?
            }
        }
        (RECIPE_MANAGER | FABRIC_MANAGER, "getRecipes", _) => {
            vm.sequence("java/util/stream/Stream", &h.recipes)?
        }
        (RECIPE_MANAGER | FABRIC_MANAGER, "getOrderedRecipes", _) => {
            let mut holders = h.recipes.clone();
            holders.sort_by_key(|holder| {
                vm.obj(*holder)
                    .ok()
                    .and_then(|obj| obj.get("#id"))
                    .and_then(|id| vm.text(id).ok().map(str::to_owned))
                    .unwrap_or_default()
            });
            vm.sequence("java/util/stream/Stream", &holders)?
        }
        (RECIPE_MANAGER | FABRIC_MANAGER, "byType", args) => {
            let recipe_type = args.first().copied().unwrap_or(Null);
            let holders = recipe_holders_of_type(h, vm, recipe_type);
            let mut map = Vec::new();
            let mut seen: Vec<Value> = Vec::new();
            for holder in holders {
                let recipe = recipe_holder_value(vm, holder);
                let Some(actual) = vm
                    .obj(recipe)
                    .ok()
                    .and_then(|obj| obj.get("#type").or_else(|| obj.get("type")))
                else {
                    continue;
                };
                let position = seen.iter().position(|existing| {
                    *existing == actual
                        || vm
                            .text(*existing)
                            .ok()
                            .zip(vm.text(actual).ok())
                            .is_some_and(|(left, right)| left == right)
                });
                let index = match position {
                    Some(index) => index,
                    None => {
                        seen.push(actual);
                        map.push(actual);
                        map.push(vm.sequence("java/util/List", &[])?);
                        seen.len() - 1
                    }
                };
                let list = map[index * 2 + 1];
                vm.obj_mut(list)?.elements.push(holder);
            }
            vm.sequence("java/util/HashMap", &map)?
        }
        (RECIPE_MANAGER | FABRIC_MANAGER, "recipeMap", _) => {
            let mut map = Vec::with_capacity(h.recipes.len() * 2);
            for holder in h.recipes.clone() {
                let id = vm.obj(holder)?.get("#id").unwrap_or(Null);
                map.push(id);
                map.push(holder);
            }
            vm.sequence("java/util/HashMap", &map)?
        }
        (RECIPE_ACCESS, "getRecipeManager" | "getRecipeManagerOrThrow", []) => {
            vm.alloc(RECIPE_MANAGER)?
        }
        (REGISTRY, "register", [registry, key, value]) if vm.text(*registry)? == "RECIPE_SERIALIZER" => {
            let ident = vm.obj(*key)?.get("#id").unwrap_or(*key);
            let id = vm.text(ident)?.to_owned();
            if !h.owns_id(&id) {
                return Err("foreign registration".into());
            }
            vm.set(*value, "#id", ident)?;
            if h.game.registered.len() >= 4096 {
                return Err("registry limit".into());
            }
            h.game
                .registered
                .insert(format!("RECIPE_SERIALIZER/{id}"), *value);
            *value
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}
