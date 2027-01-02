// The launcher only ships on iOS/iPadOS, where NSValue's `CGRectValue` and
// `valueWithCGRect:` are the API. The host regression test compiles the same
// source on macOS, where those selectors do not exist; this header declares
// a bytes-backed shim there. On iOS the guard leaves the file empty.
#ifndef NCLR_CGRECT_SHIM_H
#define NCLR_CGRECT_SHIM_H
#if !TARGET_OS_IPHONE
#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
@interface NSValue (CGRectShim)
+ (NSValue *)valueWithCGRect:(CGRect)rect;
- (CGRect)CGRectValue;
@end
#endif
#endif
