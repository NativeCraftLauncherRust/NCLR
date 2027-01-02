#import "NCLRControlLayout.h"
#import "NCLRCGRectShim.h"
#import <math.h>

#if !TARGET_OS_IPHONE
@implementation NSValue (CGRectShim)
+ (NSValue *)valueWithCGRect:(CGRect)rect {
    return [NSValue valueWithBytes:&rect objCType:@encode(CGRect)];
}
- (CGRect)CGRectValue {
    CGRect rect;
    [self getValue:&rect];
    return rect;
}
@end
#endif

static NSString *const NCLRQuartzFormat = @"quartz-native";
static NSString *const NCLRDefaultLayer = @"default";

@implementation NCLRControlAction
- (instancetype)initWithKeys:(NSArray<NSString *> *)keys
                mouseButton:(NSInteger)mouseButton
                      scroll:(CGPoint)scroll
                     special:(nullable NSString *)special {
    if (!(self = [super init])) return nil;
    _keys = [keys copy] ?: @[];
    _mouseButton = mouseButton;
    _scroll = scroll;
    _special = [special copy];
    return self;
}
@end

@implementation NCLRControlButton {
    NSDictionary<NSString *, id> *_raw;
}
- (instancetype)initWithIdentifier:(NSString *)identifier
                              kind:(NSString *)kind
                              rect:(CGRect)rect
                           actions:(NSDictionary<NSString *, NCLRControlAction *> *)actions
                        visibility:(nullable NSString *)visibility
                            toggle:(BOOL)toggle
                       passThrough:(BOOL)passThrough
                         swipeable:(BOOL)swipeable
                       forwardLock:(BOOL)forwardLock
                    doubleTapSprint:(BOOL)doubleTapSprint
                             layer:(nullable NSString *)layer
                      targetLayers:(NSArray<NSString *> *)targetLayers
                               raw:(NSDictionary<NSString *, id> *)raw {
    if (!(self = [super init])) return nil;
    _identifier = [identifier copy];
    _kind = [kind copy];
    _rect = rect;
    _actions = [actions copy];
    _visibility = [visibility copy];
    _toggle = toggle;
    _passThrough = passThrough;
    _swipeable = swipeable;
    _forwardLock = forwardLock;
    _doubleTapSprint = doubleTapSprint;
    _layer = [layer copy];
    _targetLayers = [targetLayers copy];
    _raw = [raw copy];
    return self;
}
- (NSDictionary<NSString *, id> *)raw { return _raw ?: @{}; }
@end

/// GLFW 3.x numeric key codes (as used by Pojav/FCL/ZL2 layout JSON) to
/// launcher key names. The mapping lives only at this import boundary; the
/// rest of the launcher speaks launcher key names and HID usages.
static NSString *NCLRNameForGLFW(NSInteger code) {
    if (code >= 48 && code <= 57) return [NSString stringWithFormat:@"%c", (char)('0' + code - 48)];
    if (code >= 65 && code <= 90) return [NSString stringWithFormat:@"%c", (char)('a' + code - 65)];
    if (code >= 97 && code <= 122) return [NSString stringWithFormat:@"%c", (char)(code - 97 + 'a')];
    if (code >= 290 && code <= 314) return [NSString stringWithFormat:@"f%ld", (long)(code - 289)];
    if (code >= 320 && code <= 329) return [NSString stringWithFormat:@"keypad.%ld", (long)(code - 320)];
    if (code >= 33 && code <= 47) {
        switch (code) {
            case 32: return @"space";
            case 33: return @"1"; case 34: return @"'"; case 35: return @"#";
            case 36: return @"$"; case 37: return @"5"; case 38: return @"&";
            case 39: return @"apostrophe"; case 40: return @"("; case 41: return @")";
            case 42: return @"keypad.multiply"; case 43: return @"equal";
            case 44: return @"comma"; case 45: return @"minus";
            case 46: return @"period"; case 47: return @"slash";
        }
    }
    if (code >= 58 && code <= 64) {
        switch (code) {
            case 58: return @"semicolon"; case 59: return @"semicolon";
            case 60: return @"comma"; case 61: return @"equal";
            case 62: return @"period"; case 63: return @"slash";
            case 64: return @"2";
        }
    }
    if (code >= 91 && code <= 96) {
        switch (code) {
            case 91: return @"left.bracket"; case 92: return @"backslash";
            case 93: return @"right.bracket"; case 94: return @"6";
            case 95: return @"minus"; case 96: return @"grave.accent";
        }
    }
    switch (code) {
        case 256: return @"escape"; case 257: return @"enter"; case 258: return @"tab";
        case 259: return @"backspace"; case 260: return @"insert"; case 261: return @"delete";
        case 262: return @"right"; case 263: return @"left";
        case 264: return @"down"; case 265: return @"up";
        case 266: return @"page.up"; case 267: return @"page.down";
        case 268: return @"home"; case 269: return @"end";
        case 280: return @"caps.lock"; case 282: return @"num.lock";
        case 330: return @"keypad.add"; case 331: return @"keypad.subtract";
        case 332: return @"keypad.multiply"; case 333: return @"keypad.divide";
        case 334: return @"keypad.period"; case 335: return @"keypad.enter";
        case 340: return @"left.shift"; case 341: return @"right.shift";
        case 342: return @"left.control"; case 343: return @"right.control";
        case 344: return @"left.alt"; case 345: return @"right.alt";
        case 346: return @"left.win"; case 347: return @"right.win";
        case 348: return @"menu";
        default: return nil;
    }
}

static CGFloat NCLRNumber(id value, CGFloat fallback) {
    if (![value isKindOfClass:NSNumber.class] || !isfinite([(NSNumber *)value doubleValue])) {
        return fallback;
    }
    return [(NSNumber *)value doubleValue];
}

static BOOL NCLRFlag(id value) {
    return [value isKindOfClass:NSNumber.class] && [(NSNumber *)value boolValue];
}

static NSArray<NSString *> *NCLRKeyNames(id value) {
    NSMutableArray<NSString *> *names = [NSMutableArray array];
    if ([value isKindOfClass:NSArray.class]) {
        for (id item in (NSArray *)value) {
            if ([item isKindOfClass:NSNumber.class]) {
                NSString *name = NCLRNameForGLFW([(NSNumber *)item integerValue]);
                if (name) [names addObject:name];
            } else if ([item isKindOfClass:NSString.class] && [(NSString *)item length] > 0) {
                [names addObject:item];
            }
        }
    } else if ([value isKindOfClass:NSNumber.class]) {
        NSString *name = NCLRNameForGLFW([(NSNumber *)value integerValue]);
        if (name) [names addObject:name];
    } else if ([value isKindOfClass:NSString.class] && [(NSString *)value length] > 0) {
        [names addObject:value];
    }
    return names;
}

static NCLRControlAction *NCLRParseAction(id value) {
    NSInteger mouse = -1;
    CGPoint scroll = CGPointZero;
    NSString *special = nil;
    NSMutableArray<NSString *> *keys = [NSMutableArray array];
    if ([value isKindOfClass:NSArray.class] || [value isKindOfClass:NSNumber.class] ||
        [value isKindOfClass:NSString.class]) {
        [keys addObjectsFromArray:NCLRKeyNames(value)];
    } else if ([value isKindOfClass:NSDictionary.class]) {
        NSDictionary *d = value;
        [keys addObjectsFromArray:NCLRKeyNames(d[@"keys"] ?: d[@"key"] ?: d[@"keycodes"])];
        NSString *mouseName = d[@"mouse_button"] ?: d[@"mouseButton"] ?: d[@"mouse"];
        if ([mouseName isKindOfClass:NSString.class]) {
            NSString *lower = mouseName.lowercaseString;
            if ([lower isEqualToString:@"left"] || [lower isEqualToString:@"mouseleft"]) mouse = 0;
            else if ([lower isEqualToString:@"right"] || [lower isEqualToString:@"mouseright"]) mouse = 1;
            else if ([lower isEqualToString:@"middle"] || [lower isEqualToString:@"mousemiddle"]) mouse = 2;
        } else if ([d[@"mouseButton"] isKindOfClass:NSNumber.class]) {
            mouse = [d[@"mouseButton"] integerValue];
        }
        scroll = CGPointMake(NCLRNumber(d[@"scrollX"], 0), NCLRNumber(d[@"scrollY"], 0));
        special = [d[@"action"] isKindOfClass:NSString.class] ? d[@"action"] : nil;
    }
    return [[NCLRControlAction alloc] initWithKeys:keys mouseButton:mouse
                                            scroll:scroll special:special];
}

/// Normalises one button from any recognised source into the declarative
/// model. Pojav/FCL/ZL2/Prisma differ in key names, but all carry a rect and
/// a primary key or mouse action.
static NCLRControlButton *NCLRParseButton(NSDictionary<NSString *, id> *raw, NSInteger index) {
    NSString *identifier = [raw[@"id"] isKindOfClass:NSString.class] ? raw[@"id"] : nil;
    if (identifier.length == 0) identifier = [raw[@"name"] isKindOfClass:NSString.class] ? raw[@"name"] : nil;
    if (identifier.length == 0) identifier = [NSString stringWithFormat:@"button.%ld", (long)index];
    NSString *kind = [raw[@"kind"] isKindOfClass:NSString.class] ? raw[@"kind"] : @"key";

    // Quartz/controlify style: {x,y,width,height} fractions; Pojav style:
    // {x,y,width,height} in dp on a canvas (default 360x640) or already
    // fractions when <= 1.
    CGFloat x = NCLRNumber(raw[@"x"], 0);
    CGFloat y = NCLRNumber(raw[@"y"], 0);
    CGFloat w = NCLRNumber(raw[@"width"] ?: raw[@"w"], 0.1);
    CGFloat h = NCLRNumber(raw[@"height"] ?: raw[@"h"], 0.1);
    if (x > 1.0 || y > 1.0 || w > 1.0 || h > 1.0) {
        // Pixel coordinates on a declared canvas; brought back to fractions.
        CGFloat canvasW = NCLRNumber(raw[@"@canvasW"], 360.0);
        CGFloat canvasH = NCLRNumber(raw[@"@canvasH"], 640.0);
        x /= canvasW; y /= canvasH; w /= canvasW; h /= canvasH;
    }
    x = fmin(fmax(x, 0.0), 1.0); y = fmin(fmax(y, 0.0), 1.0);
    w = fmin(fmax(w, 0.01), 1.0 - x); h = fmin(fmax(h, 0.01), 1.0 - y);

    NSMutableDictionary<NSString *, NCLRControlAction *> *actions = [NSMutableDictionary dictionary];
    // `actions` may be a map of named actions (RML/quartz) or one action;
    // Pojav-family files carry a top-level `keys`/`keycodes`/`mouseButton`.
    id namedActions = raw[@"actions"];
    if ([namedActions isKindOfClass:NSDictionary.class]) {
        for (NSString *name in (NSDictionary *)namedActions) {
            NSString *slot = nil;
            NSString *lower = name.lowercaseString;
            if ([lower isEqualToString:@"primary"] || [lower isEqualToString:@"onclick"] ||
                [lower isEqualToString:@"click"] || [lower isEqualToString:@"tap"]) slot = @"primary";
            else if ([lower containsString:@"long"]) slot = @"long";
            else if ([lower containsString:@"double"]) slot = @"double";
            else if ([lower containsString:@"extra"]) slot = @"extra";
            if (slot) actions[slot] = NCLRParseAction(namedActions[name]);
        }
    } else if (namedActions) {
        actions[@"primary"] = NCLRParseAction(namedActions);
    }
    if (!actions[@"primary"]) {
        id primaryValue = raw[@"action"] ?: raw[@"keys"] ?: raw[@"keycodes"] ?: raw[@"key"];
        if (!primaryValue && raw[@"mouseButton"]) {
            primaryValue = @{@"mouseButton": raw[@"mouseButton"]};
        }
        actions[@"primary"] = NCLRParseAction(primaryValue);
    }
    if (raw[@"longClickActions"]) actions[@"long"] = NCLRParseAction(raw[@"longClickActions"]);
    if (raw[@"doubleClickActions"]) actions[@"double"] = NCLRParseAction(raw[@"doubleClickActions"]);
    if (raw[@"extraActions"]) actions[@"extra"] = NCLRParseAction(raw[@"extraActions"]);
    NSArray<NSString *> *targetLayers = [raw[@"targetLayers"] isKindOfClass:NSArray.class]
        ? raw[@"targetLayers"] : @[];
    return [[NCLRControlButton alloc] initWithIdentifier:identifier
                                                    kind:kind
                                                    rect:CGRectMake(x, y, w, h)
                                                 actions:actions
                                              visibility:raw[@"visibility"]
                                                  toggle:NCLRFlag(raw[@"toggle"])
                                             passThrough:NCLRFlag(raw[@"passThrough"] ?: raw[@"pass_through"])
                                               swipeable:NCLRFlag(raw[@"swipeable"])
                                             forwardLock:NCLRFlag(raw[@"forwardLock"])
                                          doubleTapSprint:NCLRFlag(raw[@"doubleTapSprint"])
                                                   layer:raw[@"layer"]
                                            targetLayers:targetLayers
                                                     raw:raw];
}

@implementation NCLRControlLayout {
    NSArray<NSDictionary<NSString *, id> *> *_rawButtons;
}
- (instancetype)initWithIdentifier:(NSString *)identifier
                              name:(NSString *)name
                      sourceFormat:(NSString *)sourceFormat
                            canvas:(CGSize)canvas
                            layers:(NSArray<NSString *> *)layers
                        rawPayload:(NSDictionary<NSString *, id> *)rawPayload
                      rawButtons:(NSArray<NSDictionary<NSString *, id> *> *)rawButtons {
    if (!(self = [super init])) return nil;
    _identifier = [identifier copy] ?: @"imported";
    _name = [name copy] ?: _identifier;
    _sourceFormat = [sourceFormat copy];
    _canvas = canvas;
    _layers = [layers copy] ?: @[NCLRDefaultLayer];
    _rawPayload = [rawPayload copy];
    _rawButtons = [rawButtons copy];
    NSMutableArray<NCLRControlButton *> *buttons = [NSMutableArray arrayWithCapacity:rawButtons.count];
    for (NSInteger i = 0; i < (NSInteger)rawButtons.count; i += 1) {
        [buttons addObject:NCLRParseButton(rawButtons[(NSUInteger)i], i)];
    }
    _buttons = [buttons copy];
    return self;
}

+ (NSString *)keyNameForKeyCode:(NSInteger)code {
    return NCLRNameForGLFW(code);
}

+ (instancetype)importQuartz:(NSDictionary<NSString *, id> *)json {
    NSArray *buttons = json[@"buttons"];
    if (![buttons isKindOfClass:NSArray.class]) return nil;
    NSMutableArray<NSDictionary<NSString *, id> *> *rows = [NSMutableArray array];
    for (id item in buttons) {
        if ([item isKindOfClass:NSDictionary.class]) [rows addObject:item];
    }
    NSArray *layers = json[@"layers"];
    NSMutableArray<NSString *> *layerNames = [NSMutableArray arrayWithObject:NCLRDefaultLayer];
    if ([layers isKindOfClass:NSArray.class]) {
        for (id layer in layers) {
            if ([layer isKindOfClass:NSDictionary.class] && [layer[@"id"] isKindOfClass:NSString.class]) {
                [layerNames addObject:layer[@"id"]];
            } else if ([layer isKindOfClass:NSString.class]) {
                [layerNames addObject:layer];
            }
        }
    }
    NSArray *canvas = json[@"canvas"];
    CGSize size = CGSizeMake(canvas.count == 2 ? NCLRNumber(canvas[0], 1) : 1,
                             canvas.count == 2 ? NCLRNumber(canvas[1], 1) : 1);
    return [[self alloc] initWithIdentifier:json[@"id"] ?: @"quartz-layout"
                                       name:json[@"name"] ?: @"Imported layout"
                               sourceFormat:NCLRQuartzFormat
                                     canvas:size
                                     layers:layerNames
                                 rawPayload:json
                               rawButtons:rows];
}

/// Pojav/FCL/ZL2/Prisma files keep their own vocabulary; the importer
/// normalises what it recognises and never discards the source JSON.
+ (instancetype)importForeign:(NSDictionary<NSString *, id> *)json
                       format:(NSString *)format
                     keyList:(NSString *)keyList {
    NSArray *buttons = json[keyList];
    if (![buttons isKindOfClass:NSArray.class]) buttons = json[@"buttons"];
    if (![buttons isKindOfClass:NSArray.class]) return nil;
    NSMutableArray<NSDictionary<NSString *, id> *> *rows = [NSMutableArray array];
    for (id item in (NSArray *)buttons) {
        if (![item isKindOfClass:NSDictionary.class]) continue;
        NSMutableDictionary<NSString *, id> *row = [(NSDictionary *)item mutableCopy];
        // Pojav's `keycodes` array carries GLFW codes; keep it verbatim in
        // the raw payload while also normalising to launcher key names.
        NSArray *codes = row[@"keycodes"];
        if ([codes isKindOfClass:NSArray.class]) {
            NSMutableArray<NSString *> *names = [NSMutableArray array];
            for (id code in codes) {
                NSString *name = [code isKindOfClass:NSNumber.class] ? NCLRNameForGLFW([code integerValue]) : nil;
                if (name) [names addObject:name];
            }
            if (names.count > 0) row[@"keys"] = names;
        }
        if (!row[@"keys"] && row[@"keyCode"]) {
            NSString *name = NCLRNameForGLFW(NCLRNumber(row[@"keyCode"], -1));
            if (name) row[@"keys"] = @[name];
        }
        if (!row[@"id"]) row[@"id"] = row[@"name"] ?: [NSString stringWithFormat:@"button.%lu", (unsigned long)rows.count];
        [rows addObject:row];
    }
    return [[self alloc] initWithIdentifier:json[@"id"] ?: format
                                       name:json[@"name"] ?: format
                               sourceFormat:format
                                     canvas:CGSizeMake(NCLRNumber(json[@"canvasWidth"], 360),
                                                       NCLRNumber(json[@"canvasHeight"], 640))
                                     layers:@[NCLRDefaultLayer]
                                 rawPayload:json
                               rawButtons:rows];
}

+ (instancetype)importPojav:(NSDictionary<NSString *, id> *)json {
    return [self importForeign:json format:@"pojav" keyList:@"buttons"];
}
+ (instancetype)importFCL:(NSDictionary<NSString *, id> *)json {
    return [self importForeign:json format:@"fcl" keyList:@"buttons"];
}
+ (instancetype)importZL2:(NSDictionary<NSString *, id> *)json {
    return [self importForeign:json format:@"zl2" keyList:@"controlList"];
}
+ (instancetype)importPrisma:(NSDictionary<NSString *, id> *)json {
    return [self importForeign:json format:@"prisma" keyList:@"controls"];
}

+ (instancetype)importAny:(NSDictionary<NSString *, id> *)json {
    if (![json isKindOfClass:NSDictionary.class]) return nil;
    id source = json[@"sourceFormat"] ?: json[@"source"];
    NSString *format = [source isKindOfClass:NSString.class] ? [source lowercaseString] : nil;
    if ([format containsString:@"quartz"]) return [self importQuartz:json];
    if ([format containsString:@"pojav"]) return [self importPojav:json];
    if ([format containsString:@"fcl"]) return [self importFCL:json];
    if ([format containsString:@"zl2"]) return [self importZL2:json];
    if ([format containsString:@"prisma"]) return [self importPrisma:json];
    if ([json[@"buttons"] isKindOfClass:NSArray.class]) {
        // A quartz-native layout has declarative actions or layered buttons;
        // otherwise treat it as a Pojav-family control file.
        BOOL declarative = NO;
        for (id item in json[@"buttons"]) {
            if ([item isKindOfClass:NSDictionary.class] &&
                (item[@"actions"] || item[@"longClickActions"] || item[@"passThrough"] || item[@"toggle"])) {
                declarative = YES;
                break;
            }
        }
        return declarative ? [self importQuartz:json] : [self importPojav:json];
    }
    if ([json[@"controlList"] isKindOfClass:NSArray.class]) return [self importZL2:json];
    if ([json[@"controls"] isKindOfClass:NSArray.class]) return [self importPrisma:json];
    return nil;
}

- (NSArray<NSDictionary<NSString *, id> *> *)rowsForVisibility:(NSString *)visibility
                                                      viewport:(CGSize)viewport
                                                   activeLayer:(nullable NSString *)layer
                                                 includeMove:(BOOL)includeMove {
    NSMutableArray<NSDictionary<NSString *, id> *> *rows = [NSMutableArray array];
    for (NCLRControlButton *button in _buttons) {
        if (button.passThrough) continue;
        NSString *vis = button.visibility ?: @"game";
        if (![vis isEqualToString:@"both"] && ![vis isEqualToString:visibility]) continue;
        if (layer && button.layer && ![button.layer isEqualToString:layer] &&
            ![button.targetLayers containsObject:layer]) continue;
        if (!includeMove && [button.kind isEqualToString:@"joystick"]) continue;
        NCLRControlAction *primary = button.actions[@"primary"];
        NSMutableArray<NSString *> *keys = [primary.keys mutableCopy] ?: [NSMutableArray array];
        if (primary.mouseButton == 0) [keys addObject:@"mouseLeft"];
        else if (primary.mouseButton == 1) [keys addObject:@"mouseRight"];
        else if (primary.mouseButton == 2) [keys addObject:@"mouseMiddle"];
        if ([primary.special isEqualToString:@"keyboard"]) [keys addObject:@"keyboard"];
        if (keys.count == 0) continue;
        CGRect rect = button.rect;
        CGRect frame = CGRectMake(rect.origin.x * viewport.width,
                                  rect.origin.y * viewport.height,
                                  rect.size.width * viewport.width,
                                  rect.size.height * viewport.height);
        NSMutableDictionary<NSString *, id> *row = [NSMutableDictionary dictionary];
        row[@"id"] = button.identifier;
        row[@"frame"] = [NSValue valueWithCGRect:frame];
        row[@"keys"] = keys;
        if (button.toggle || [button.kind isEqualToString:@"joystick"]) row[@"trigger"] = @"hold";
        // Multi-action metadata stays with the row; the core ignores fields
        // it does not implement while keeping the layout lossless.
        NSMutableDictionary<NSString *, id> *extra = [NSMutableDictionary dictionary];
        for (NSString *name in @[@"long", @"double", @"extra"]) {
            NCLRControlAction *action = button.actions[name];
            if (!action) continue;
            NSMutableArray<NSString *> *list = [action.keys mutableCopy] ?: [NSMutableArray array];
            if (action.mouseButton == 0) [list addObject:@"mouseLeft"];
            else if (action.mouseButton == 1) [list addObject:@"mouseRight"];
            extra[name] = list;
        }
        if (extra.count > 0) row[@"actions"] = extra;
        if (button.doubleTapSprint) row[@"doubleTapSprint"] = @YES;
        [rows addObject:row];
    }
    return rows;
}

- (NSArray<NSDictionary<NSString *, id> *> *)synthRowsForViewport:(CGSize)viewport
                                                      activeLayer:(NSString *)layer {
    return [self rowsForVisibility:@"game" viewport:viewport activeLayer:layer includeMove:YES];
}

- (NSArray<NSDictionary<NSString *, id> *> *)menuSynthRowsForViewport:(CGSize)viewport {
    return [self rowsForVisibility:@"menu" viewport:viewport activeLayer:nil includeMove:NO];
}

@end
