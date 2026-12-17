#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

FOUNDATION_EXPORT const CGFloat NCLRTouchpadMaximumSensitivity;

@interface NCLRTouchpadProfile : NSObject

@property (nonatomic, copy) NSString *movement;
@property (nonatomic, copy) NSString *interaction;
/// Camera turn speed for look drags: 100% is the stock speed, 200% turns twice as far.
@property (nonatomic, assign) CGFloat sensitivity;
/// The selected scene's opacity, multiplied by each control's opacity.
- (CGFloat)opacityForScene:(NSString *)scene;
- (void)setOpacity:(CGFloat)opacity forScene:(NSString *)scene;

- (instancetype)initWithDocumentsDirectory:(NSString *)documentsDirectory NS_DESIGNATED_INITIALIZER;
- (instancetype)init NS_UNAVAILABLE;
- (BOOL)prepareForGameWithError:(NSError * _Nullable * _Nullable)error;
- (BOOL)saveWithError:(NSError * _Nullable * _Nullable)error;

@end

NSArray<NSString *> *NCLRTouchpadSceneTitles(void);
NSArray<NSString *> *NCLRTouchpadSceneIdentifiers(void);
UIView *NCLRTouchpadPreview(NCLRTouchpadProfile *profile, NSUInteger sceneIndex);
BOOL NCLRTouchpadWorldControlAtPoint(NCLRTouchpadProfile *profile, CGPoint point, CGSize viewport);

/// The shell's platform touch overlay experiment. While the environment
/// carries HORIZON_IOS_PLATFORM_TOUCH, every scene of the launcher's touchpad
/// is drawn by UIKit above the game window; its buttons synthesize keys and
/// mouse buttons (or ask the engine to toggle the keyboard), and touches
/// outside the buttons are forwarded to the engine for look, hotbar taps and
/// menu pointers. The engine keeps raw touches and those input actions.
@interface NCLRPlatformTouchOverlay : NSObject
/// Follows the game window and the engine's touchpad scene. Call from the
/// input heartbeat and whenever the game window becomes key.
+ (instancetype)shared;
- (void)refresh;
/// Drops the overlay window and releases every synthesized key.
- (void)stop;
@end

@class NCLRAccountPalette;

@interface NCLRTouchpadEditorController : UIViewController

- (instancetype)initWithProfile:(NCLRTouchpadProfile *)profile palette:(NCLRAccountPalette *)palette;
- (instancetype)initWithNibName:(nullable NSString *)nibNameOrNil bundle:(nullable NSBundle *)nibBundleOrNil NS_UNAVAILABLE;
- (instancetype)initWithCoder:(NSCoder *)coder NS_UNAVAILABLE;

@end

/// The keyboard-shaped key picker both touch controllers share. Touchpad
/// records may bind any key the picker shows; the keypad layout only accepts
/// the values its engine path recognises, so callers pass that set to hide
/// the rest instead of offering keys the game would ignore.
@interface NCLRTouchpadKeyPickerController : UIViewController

/// The key the control binds now. Shown as the picker's selection.
@property (nonatomic, copy, nullable) NSString *currentKey;
/// The combination the control binds now, or nil/empty for a single key.
@property (nonatomic, copy, nullable) NSArray<NSString *> *currentCombination;
/// Called with every picked key, combination mode first. The keypad passes
/// single keys only; touchpad keeps combinations.
@property (nonatomic, copy, nullable) void (^onPick)(NSArray<NSString *> *keys, BOOL combination);
@property (nonatomic, strong, nullable) UIColor *accentColor;
@property (nonatomic, strong, nullable) NCLRAccountPalette *palette;
/// Keys the caller will accept, compared through the same alias as the
/// picker. Nil shows every key.
@property (nonatomic, copy, nullable) NSSet<NSString *> *allowedKeys;
/// Whether the combination switch is offered. Keypad bindings hold one key.
@property (nonatomic, assign) BOOL allowsCombination;
/// The toolbar title.
@property (nonatomic, copy, nullable) NSString *pickerTitle;

@end

NS_ASSUME_NONNULL_END
