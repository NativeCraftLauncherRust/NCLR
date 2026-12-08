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

@class NCLRAccountPalette;

@interface NCLRTouchpadEditorController : UIViewController

- (instancetype)initWithProfile:(NCLRTouchpadProfile *)profile palette:(NCLRAccountPalette *)palette;
- (instancetype)initWithNibName:(nullable NSString *)nibNameOrNil bundle:(nullable NSBundle *)nibBundleOrNil NS_UNAVAILABLE;
- (instancetype)initWithCoder:(NSCoder *)coder NS_UNAVAILABLE;

@end

NS_ASSUME_NONNULL_END
