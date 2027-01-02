#import <UIKit/UIKit.h>
#import "NCLRKeyMouseSynth.h"
#import "NCLRMenuPointerSynth.h"

NS_ASSUME_NONNULL_BEGIN

@class NCLRKeyMouseSynthView;

/// The `touch_input` mod hook's decision for one finger while a
/// TouchController mod is enabled. `Pending` defers the finger one frame
/// until the engine has run the hook.
typedef NS_ENUM(NSInteger, NCLRKeyMouseClaim) {
    NCLRKeyMouseClaimFree,
    NCLRKeyMouseClaimClaimed,
    NCLRKeyMouseClaimPending,
};

@protocol NCLRKeyMouseSynthViewDelegate <NSObject>
- (void)synthView:(NCLRKeyMouseSynthView *)view didEmitEvent:(NCLRKeyMouseEvent *)event;
@optional
- (void)synthViewDidRequestKeyboard:(NCLRKeyMouseSynthView *)view;
/// Forwards a finger to the engine's `touch_input` mod hook before the
/// synth sees it. Called again on every tick for pending fingers.
- (NCLRKeyMouseClaim)synthView:(NCLRKeyMouseSynthView *)view
                  claimTouch:(NSUInteger)identifier
                       phase:(NCLRKeyMouseTouchPhase)phase
                       point:(CGPoint)point;
@end

/// The native, full-screen UIKit view that owns the touch gesture. It shows
/// the engine-drawn controls through (transparent) and paints a pressed
/// highlight / joystick thumb for the touches it has synthesized. It never
/// mutates game state: every action leaves as a standard key/mouse event to
/// the shell's C ABI host.
@interface NCLRKeyMouseSynthView : UIView

@property (nonatomic, weak, nullable) id<NCLRKeyMouseSynthViewDelegate> delegate;
@property (nonatomic, strong, readonly) NCLRKeyMouseSynth *synth;
@property (nonatomic, assign) BOOL debugHUD;
/// Draw a lightweight panel/label for each row. The game normally supplies
/// the real controls underneath; the simulator preview turns this on so the
/// same view can be inspected without the engine.
@property (nonatomic, assign) BOOL drawsControlChrome;
/// Menu mode: the game's menu/title is open, so touches drive the menu
/// pointer (cursor drag, L/R pair, wheel) instead of the world controls.
/// The world synth keeps its layout; its fingers are released on entry.
@property (nonatomic, assign, getter=isMenuMode) BOOL menuMode;
/// The menu pointer core behind menu mode (viewport, pair places, cursor).
@property (nonatomic, strong, readonly) NCLRMenuPointerSynth *menuSynth;
/// The keypad's own menu grid (ESC box and menu buttons) while a keypad
/// menu is open; taps on it go here before the menu pointer.
@property (nonatomic, strong, readonly) NCLRKeyMouseSynth *menuButtonSynth;
- (void)reloadMenuButtons:(NSArray<NSDictionary<NSString *, id> *> *)controls;
/// Control ids the engine reports as latched (`pressed` in the snapshot):
/// highlighted even when no finger of this view is down on them.
@property (nonatomic, copy, nullable) NSSet<NSString *> *snapshotPressedIds;
/// When a TouchController mod is enabled, every finger is offered to the
/// mod's `touch_input` hook first; claimed fingers never reach the synth.
@property (nonatomic, assign) BOOL claimMode;

- (void)reloadWithControls:(NSArray<NSDictionary<NSString *, id> *> *)controls
                  movement:(NSString *)movement
               interaction:(NSString *)interaction;
- (NSArray<NCLRKeyMouseEvent *> *)resetSynth;
/// Injects a touch by identifier (used by the simulator preview and tests).
/// UIKit's own touchesBegan/Moved/Ended go through this same entry point.
- (NSArray<NCLRKeyMouseEvent *> *)sendTouchWithIdentifier:(NSUInteger)identifier
                                                     phase:(NCLRKeyMouseTouchPhase)phase
                                                     point:(CGPoint)point
                                                      time:(NSTimeInterval)time;

@end

NS_ASSUME_NONNULL_END
