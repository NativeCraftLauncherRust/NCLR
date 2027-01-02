#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>

NS_ASSUME_NONNULL_BEGIN

/// One declarative action: pressed keys in order, an optional mouse button
/// (0 left, 1 right, 2 middle), scroll lines, or a special name (keyboard,
/// gui_toggle, layer switch). A button may have primary, long, double and
/// extra actions, as in the RML control model.
@interface NCLRControlAction : NSObject
@property (nonatomic, copy, readonly) NSArray<NSString *> *keys;
@property (nonatomic, assign, readonly) NSInteger mouseButton; // -1 none
@property (nonatomic, assign, readonly) CGPoint scroll;
@property (nonatomic, copy, nullable, readonly) NSString *special;
- (instancetype)initWithKeys:(NSArray<NSString *> *)keys
                mouseButton:(NSInteger)mouseButton
                      scroll:(CGPoint)scroll
                     special:(nullable NSString *)special NS_DESIGNATED_INITIALIZER;
- (instancetype)init NS_UNAVAILABLE;
@end

/// One button in a declarative layout. Rect is in canvas fractions (0..1)
/// and is resolved live for the device's viewport and safe area.
@interface NCLRControlButton : NSObject
@property (nonatomic, copy, readonly) NSString *identifier;
@property (nonatomic, copy, readonly) NSString *kind; // key, mouse, scroll, joystick, drawer, label
@property (nonatomic, assign, readonly) CGRect rect;
@property (nonatomic, copy, readonly) NSDictionary<NSString *, NCLRControlAction *> *actions;
@property (nonatomic, copy, nullable, readonly) NSString *visibility; // menu, game, both
@property (nonatomic, assign, readonly) BOOL toggle;
@property (nonatomic, assign, readonly) BOOL passThrough;
@property (nonatomic, assign, readonly) BOOL swipeable;
@property (nonatomic, assign, readonly) BOOL forwardLock;
@property (nonatomic, assign, readonly) BOOL doubleTapSprint;
@property (nonatomic, copy, nullable, readonly) NSString *layer;
@property (nonatomic, copy, readonly) NSArray<NSString *> *targetLayers;
@end

/// A declarative control layout: RML's `ControlLayout` shape (canvas, layers,
/// source format, raw payload kept losslessly, buttons with multi-actions),
/// with importers for Pojav/FCL/ZL2/Prisma JSON and a projector into the
/// native synth core's control rows. UIKit-free, so all of it is host tested.
@interface NCLRControlLayout : NSObject
@property (nonatomic, copy, readonly) NSString *identifier;
@property (nonatomic, copy, readonly) NSString *name;
@property (nonatomic, copy, readonly) NSString *sourceFormat; // quartz-native, pojav, fcl, zl2, prisma
@property (nonatomic, assign, readonly) CGSize canvas;
@property (nonatomic, copy, readonly) NSArray<NSString *> *layers;
@property (nonatomic, copy, readonly) NSDictionary<NSString *, id> *rawPayload;
@property (nonatomic, copy, readonly) NSArray<NCLRControlButton *> *buttons;

/// Detects the source format, normalises the file to `NCLRControlLayout`
/// and keeps the original JSON verbatim in `rawPayload`. Returns nil for
/// JSON that is not an object or has no recognisable control list.
+ (nullable instancetype)importAny:(NSDictionary<NSString *, id> *)json;
+ (nullable instancetype)importQuartz:(NSDictionary<NSString *, id> *)json;
+ (nullable instancetype)importPojav:(NSDictionary<NSString *, id> *)json;
+ (nullable instancetype)importFCL:(NSDictionary<NSString *, id> *)json;
+ (nullable instancetype)importZL2:(NSDictionary<NSString *, id> *)json;
+ (nullable instancetype)importPrisma:(NSDictionary<NSString *, id> *)json;

/// The buttons visible on `layer` in world/game mode, projected onto
/// `viewport` (fractions scaled by the canvas, clamped on screen). Buttons
/// marked `passThrough` or belonging to another layer are not included.
- (NSArray<NSDictionary<NSString *, id> *> *)synthRowsForViewport:(CGSize)viewport
                                                      activeLayer:(NSString *)layer;

/// The same projection for menu mode.
- (NSArray<NSDictionary<NSString *, id> *> *)menuSynthRowsForViewport:(CGSize)viewport;

/// Maps a GLFW or Pojav key code to a launcher key name (nil when unknown).
+ (nullable NSString *)keyNameForKeyCode:(NSInteger)code;

@end

NS_ASSUME_NONNULL_END
