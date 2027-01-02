#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>

NS_ASSUME_NONNULL_BEGIN

/// One phase of a raw menu contact, matching the engine's `ios_menu_pointer::Phase`.
typedef NS_ENUM(NSInteger, NCLRMenuPointerPhase) {
    NCLRMenuPointerPhaseStart,
    NCLRMenuPointerPhaseMove,
    NCLRMenuPointerPhaseEnd,
    NCLRMenuPointerPhaseCancel,
};

/// One action the menu pointer asks the game to perform, matching
/// `ios_menu_pointer::Action`. Everything becomes a standard mouse event:
/// `cursor` is an absolute pointer position in view points, `button` is
/// 0 left / 1 right, `lines` is wheel travel in line units.
typedef NS_ENUM(NSInteger, NCLRMenuPointerActionType) {
    NCLRMenuPointerActionCursor,
    NCLRMenuPointerActionButton,
    NCLRMenuPointerActionWheel,
};

@interface NCLRMenuPointerAction : NSObject
@property (nonatomic, readonly) NCLRMenuPointerActionType type;
/// Absolute cursor point for `Cursor`; saved-place fractions for `Save`.
@property (nonatomic, readonly) CGPoint point;
/// 0 left, 1 right for `Button`.
@property (nonatomic, readonly) NSInteger button;
@property (nonatomic, readonly, getter=isDown) BOOL down;
/// Wheel travel in line units for `Wheel`.
@property (nonatomic, readonly) CGFloat lines;
@end

/// Pure, UIKit-free port of the engine's `ios_menu_pointer::Pointer`: the raw
/// menu contacts share one owner and one cursor. One finger drags the cursor
/// (relative, scaled by `speed`), a tap clicks, a finger resting 0.5 s
/// right-clicks once, a second finger wheels. Two RML gestures join the
/// port: a double tap followed by a held drag keeps the left button down
/// while the cursor moves, and a two-finger tap right-clicks. The launcher's own places for
/// L and R (`centres`, fractions of the screen) and the size multiplier
/// (`scale`) match the engine's `set_centres`/`set_scale`; `offset` is where
/// an older engine build left the pair (`ios-menu-pointer.json`), honoured
/// for the default place. The engine's grip strip was removed there
/// (`menu-pointer-no-grip`), so dragging the pair is not part of this core.
/// Unit tested on a Mac without a simulator.
@interface NCLRMenuPointerSynth : NSObject

/// View size in points. Geometry is computed from this, so the frames and
/// hit-testing cannot disagree.
@property (nonatomic, assign) CGSize viewport;
/// The pointer drag multiplier, clamped to 0.5...10 like the engine's
/// `ios_virtual_mouse_speed` reader. 1.0 until set.
@property (nonatomic, assign) CGFloat speed;
/// The pair's own places for L and R (fractions of the screen), or NSNull/nil
/// to keep the pair at its default place.
@property (nonatomic, strong, nullable) NSValue *leftCentre;
@property (nonatomic, strong, nullable) NSValue *rightCentre;
/// The size multiplier for the pair, clamped to 0.5...2.0; 1.0 until set.
@property (nonatomic, assign) CGFloat pairScale;
/// Where an older engine build left the pair (fractions of the screen), or
/// nil for the default place. Mirrors `Pointer::with_offset`.
@property (nonatomic, strong, nullable) NSValue *offset;

/// The cursor the drag moves (view points). The engine starts a menu at the
/// screen centre when its cursor was never placed; the host sets this once
/// when the menu opens.
@property (nonatomic, assign) CGPoint cursor;
/// `NO` until the host gives the first cursor position.
@property (nonatomic, assign, getter=isCursorValid) BOOL cursorValid;

/// The drawn rectangles and the button frames: drawing and hit-testing both
/// use these.
- (CGRect)leftButtonFrame;
- (CGRect)rightButtonFrame;

/// A contact. Coordinates are view points. `identifier` is the stable UITouch
/// pointer value; `time` is CACurrentMediaTime().
- (NSArray<NCLRMenuPointerAction *> *)touch:(NSUInteger)identifier
                                      phase:(NCLRMenuPointerPhase)phase
                                      point:(CGPoint)point
                                       time:(NSTimeInterval)time;
/// Call every frame: the resting finger's one-time right click.
- (NSArray<NCLRMenuPointerAction *> *)tick:(NSTimeInterval)time;
/// Release every held button. Used when the menu closes or the overlay is
/// removed. Always safe to call twice. The pair's place and centres survive.
- (NSArray<NCLRMenuPointerAction *> *)reset;

/// Buttons (0/1) currently held by a finger, for the pressed highlight.
- (NSSet<NSNumber *> *)pressedButtons;
/// Number of live fingers (for a debug HUD).
@property (nonatomic, readonly) NSUInteger activeContactCount;
/// `NO` when the identifier is not known (already ended/reset).
- (BOOL)ownsTouch:(NSUInteger)identifier;

@end

NS_ASSUME_NONNULL_END
