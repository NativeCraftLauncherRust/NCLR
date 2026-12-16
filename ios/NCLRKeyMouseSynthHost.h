#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

/// Whether the native (UIKit) touch synthesizer should take over the game's
/// touchpad world controls. On by default; `disable-native-synth.txt` in
/// Documents or `NCLR_NATIVE_KEYMOUSE_SYNTH=0` restores the old engine path.
FOUNDATION_EXPORT BOOL NCLRKeyMouseSynthEnabled(void);

/// Installs/removes the transparent native view that receives game-world
/// touches and synthesizes keyboard/mouse events. The menu and native text
/// views stay on their existing engine/UIKit paths; the overlay is hidden
/// while a menu owns the fingers so those paths keep working.
@interface NCLRKeyMouseSynthHost : NSObject
+ (instancetype)shared;
- (void)start;
- (void)stop;
/// Exposed for tests/diagnostics; the start timer calls it every 80 ms.
- (void)refresh;
@end

NS_ASSUME_NONNULL_END
