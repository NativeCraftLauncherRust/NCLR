#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>

NS_ASSUME_NONNULL_BEGIN

/// One event the native touch controls ask the engine to perform. Everything
/// here is a standard keyboard/mouse input; the synth never writes game state.
typedef NS_ENUM(NSInteger, NCLRKeyMouseEventType) {
    NCLRKeyMouseEventKey,
    NCLRKeyMouseEventMouseButton,
    NCLRKeyMouseEventMouseMove,
    NCLRKeyMouseEventLook,
    NCLRKeyMouseEventScroll,
    NCLRKeyMouseEventKeyboard,
};

@interface NCLRKeyMouseEvent : NSObject

@property (nonatomic, readonly) NCLRKeyMouseEventType type;
/// USB HID keyboard usage for `NCLRKeyMouseEventKey`.
@property (nonatomic, readonly) uint16_t usage;
@property (nonatomic, readonly, getter=isDown) BOOL down;
@property (nonatomic, readonly) BOOL repeat;
/// 0 left, 1 right, 2 middle for `NCLRKeyMouseEventMouseButton`.
@property (nonatomic, readonly) NSInteger button;
/// Absolute pointer in view points for `NCLRKeyMouseEventMouseMove`.
@property (nonatomic, readonly) CGPoint point;
/// View-point delta for Look / wheel lines for Scroll.
@property (nonatomic, readonly) CGFloat dx;
@property (nonatomic, readonly) CGFloat dy;

+ (instancetype)keyWithUsage:(uint16_t)usage down:(BOOL)down repeat:(BOOL)repeat;
+ (instancetype)mouseButton:(NSInteger)button down:(BOOL)down;
+ (instancetype)mouseMoveToPoint:(CGPoint)point;
+ (instancetype)lookDX:(CGFloat)dx dy:(CGFloat)dy;
+ (instancetype)scrollDX:(CGFloat)dx dy:(CGFloat)dy;
+ (instancetype)keyboardEvent;

@end

typedef NS_ENUM(NSInteger, NCLRKeyMouseTouchPhase) {
    NCLRKeyMouseTouchBegan,
    NCLRKeyMouseTouchMoved,
    NCLRKeyMouseTouchEnded,
    NCLRKeyMouseTouchCancelled,
};

/// Pure, UIKit-free conversion of one touchpad scene into standard key/mouse
/// events. The launcher's native view owns the gesture; this object owns the
/// pressed-key bookkeeping (multi-touch, combo order, latch, reset) so it can
/// be unit tested on a Mac without a simulator.
@interface NCLRKeyMouseSynth : NSObject

/// Rows from `NCLRTouchpadRuntimeWorldRecords`: `id`, saved record fields, and
/// a `frame` NSValue(CGRect) in view points.
@property (nonatomic, copy, readonly) NSArray<NSDictionary<NSString *, id> *> *controls;
@property (nonatomic, assign) CGSize viewport;
@property (nonatomic, copy, readonly) NSString *movement;
@property (nonatomic, copy, readonly) NSString *interaction;
/// RML's forwardLock: two quick forward taps hold the sprint key until
/// the forward direction is released. Used by the keypad/pixel relay.
@property (nonatomic, assign) BOOL doubleTapSprintEnabled;

- (instancetype)initWithControls:(NSArray<NSDictionary<NSString *, id> *> *)controls
                        movement:(NSString *)movement
                     interaction:(NSString *)interaction
    NS_DESIGNATED_INITIALIZER;
- (instancetype)init NS_UNAVAILABLE;

/// Replace the layout. Any pressed key/button is released first; pass its
/// events to the same sink before installing the new layout.
- (NSArray<NCLRKeyMouseEvent *> *)replaceControls:(NSArray<NSDictionary<NSString *, id> *> *)controls
                                          movement:(NSString *)movement
                                       interaction:(NSString *)interaction
                                          viewport:(CGSize)viewport;

/// A contact. Coordinates are view points. `identifier` is the stable UITouch
/// pointer value; `time` is CACurrentMediaTime().
- (NSArray<NCLRKeyMouseEvent *> *)touch:(NSUInteger)identifier
                                  phase:(NCLRKeyMouseTouchPhase)phase
                                  point:(CGPoint)point
                                   time:(NSTimeInterval)time;

/// Call every frame for hold-to-mine and repeat triggers.
- (NSArray<NCLRKeyMouseEvent *> *)tick:(NSTimeInterval)time;

/// Release every held key/button and latch. Used on background, mode change,
/// overlay removal and layout replacement. Always safe to call twice.
- (NSArray<NCLRKeyMouseEvent *> *)reset;
/// Index of the control whose frame contains `point`, or -1.
- (NSInteger)hitBindingAtPoint:(CGPoint)point;
/// Releases only what one finger holds, for a touch a mod claimed.
- (NSArray<NCLRKeyMouseEvent *> *)cancelTouch:(NSUInteger)identifier;

/// Control ids currently held by a finger or a latch, for the native view's
/// pressed highlight.
- (NSSet<NSString *> *)pressedControlIdentifiers;
/// Where the joystick thumb is (view points), or `{NAN, NAN}` when idle.
- (CGPoint)joystickThumbPoint;
/// `NO` when the identifier is not known (already ended/reset).
- (BOOL)ownsTouch:(NSUInteger)identifier;
/// Number of live fingers currently owned by the synth (for the debug HUD).
@property (nonatomic, readonly) NSUInteger activeContactCount;

/// USB HID keyboard usage for a launcher key name ("W", "Esc", "keypad.5",
/// "mouseLeft" is not a key). 0 when unknown.
+ (uint16_t)usageForKeyName:(NSString *)name;

@end

NS_ASSUME_NONNULL_END
