#import <UIKit/UIKit.h>
#import "NCLRKeyMouseSynth.h"

NS_ASSUME_NONNULL_BEGIN

@class NCLRKeyMouseSynthView;

@protocol NCLRKeyMouseSynthViewDelegate <NSObject>
- (void)synthView:(NCLRKeyMouseSynthView *)view didEmitEvent:(NCLRKeyMouseEvent *)event;
@optional
- (void)synthViewDidRequestKeyboard:(NCLRKeyMouseSynthView *)view;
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
