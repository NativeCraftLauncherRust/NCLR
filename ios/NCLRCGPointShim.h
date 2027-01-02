// The launcher only ships on iOS and iPadOS, where NSValue's `CGPointValue`
// and `valueWithCGPoint:` are the API. The host regression tests compile the
// same sources on macOS, where UIKit does not exist, so this header gives
// those two selectors a bytes-backed shim there. On iOS the guard leaves the
// file empty and the real UIKit implementation answers.
#ifndef NCLR_CGPOINT_SHIM_H
#define NCLR_CGPOINT_SHIM_H
#if !TARGET_OS_IPHONE
#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
@interface NSValue (CGPointShim)
+ (NSValue *)valueWithCGPoint:(CGPoint)point;
- (CGPoint)CGPointValue;
@end
#endif
#endif
