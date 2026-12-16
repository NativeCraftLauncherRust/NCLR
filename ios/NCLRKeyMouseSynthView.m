#import "NCLRKeyMouseSynthView.h"
#import <QuartzCore/QuartzCore.h>
#import <math.h>

@interface NCLRKeyMouseSynthView () {
    CADisplayLink *_tickLink;
    NSMutableArray<NSString *> *_hudLines;
}
@property (nonatomic, strong, readwrite) NCLRKeyMouseSynth *synth;
@end

@implementation NCLRKeyMouseSynthView

- (instancetype)initWithFrame:(CGRect)frame {
    self = [super initWithFrame:frame];
    if (!self) return nil;
    self.backgroundColor = UIColor.clearColor;
    self.opaque = NO;
    self.multipleTouchEnabled = YES;
    self.contentMode = UIViewContentModeRedraw;
    self.accessibilityElementsHidden = YES;
    _hudLines = [NSMutableArray array];
    _synth = [[NCLRKeyMouseSynth alloc] initWithControls:@[] movement:@"dpad" interaction:@"crosshair"];
    return self;
}

- (void)didMoveToWindow {
    [super didMoveToWindow];
    if (self.window) {
        if (!_tickLink) {
            _tickLink = [CADisplayLink displayLinkWithTarget:self selector:@selector(tick:)];
            _tickLink.preferredFramesPerSecond = 60;
            [_tickLink addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
        }
    } else {
        [_tickLink invalidate];
        _tickLink = nil;
    }
}

- (void)dealloc {
    [_tickLink invalidate];
}

- (NSArray<NCLRKeyMouseEvent *> *)resetSynth {
    NSArray<NCLRKeyMouseEvent *> *events = [self.synth reset];
    [self emitEvents:events];
    [self setNeedsDisplay];
    return events;
}

- (void)reloadWithControls:(NSArray<NSDictionary<NSString *, id> *> *)controls
                  movement:(NSString *)movement
               interaction:(NSString *)interaction {
    NSArray<NCLRKeyMouseEvent *> *released = [self.synth replaceControls:controls
                                                                 movement:movement
                                                              interaction:interaction
                                                                 viewport:self.bounds.size];
    [self emitEvents:released];
    [self setNeedsDisplay];
}

- (void)emitEvents:(NSArray<NCLRKeyMouseEvent *> *)events {
    for (NCLRKeyMouseEvent *event in events) {
        if (event.type == NCLRKeyMouseEventKeyboard) {
            if ([self.delegate respondsToSelector:@selector(synthViewDidRequestKeyboard:)]) {
                [self.delegate synthViewDidRequestKeyboard:self];
            }
        } else {
            [self.delegate synthView:self didEmitEvent:event];
        }
        if (self.debugHUD) [self recordHUDEvent:event];
    }
    if (self.debugHUD && events.count > 0) [self setNeedsDisplay];
}

static NSString *NCLRShortKeyName(uint16_t usage) {
    if (usage >= 0x04 && usage <= 0x1D) return [NSString stringWithFormat:@"%c", (char)('A' + usage - 0x04)];
    switch (usage) {
        case 0x1E: return @"1"; case 0x1F: return @"2"; case 0x20: return @"3";
        case 0x21: return @"4"; case 0x22: return @"5"; case 0x23: return @"6";
        case 0x24: return @"7"; case 0x25: return @"8"; case 0x26: return @"9";
        case 0x27: return @"0"; case 0x28: return @"Enter"; case 0x29: return @"Esc";
        case 0x2A: return @"Backspace"; case 0x2B: return @"Tab"; case 0x2C: return @"Space";
        case 0x3A: return @"F1"; case 0x3B: return @"F2"; case 0x3C: return @"F3";
        case 0x3D: return @"F4"; case 0x3E: return @"F5"; case 0x3F: return @"F6";
        case 0x40: return @"F7"; case 0x41: return @"F8"; case 0x42: return @"F9";
        case 0x43: return @"F10"; case 0x44: return @"F11"; case 0x45: return @"F12";
        case 0xE0: return @"LCtrl"; case 0xE1: return @"LShift"; case 0xE2: return @"LAlt";
        case 0xE5: return @"RShift"; case 0xE4: return @"RCtrl"; case 0xE6: return @"RAlt";
        default: return [NSString stringWithFormat:@"HID 0x%02X", usage];
    }
}

- (void)recordHUDEvent:(NCLRKeyMouseEvent *)event {
    NSString *line = nil;
    switch (event.type) {
        case NCLRKeyMouseEventKey:
            line = [NSString stringWithFormat:@"KEY %@ %@%@", event.isDown ? @"↓" : @"↑",
                    NCLRShortKeyName(event.usage), event.repeat ? @" (repeat)" : @""];
            break;
        case NCLRKeyMouseEventMouseButton:
            line = [NSString stringWithFormat:@"MOUSE %@ %@", event.isDown ? @"↓" : @"↑",
                    event.button == 0 ? @"L" : event.button == 1 ? @"R" : @"M"];
            break;
        case NCLRKeyMouseEventMouseMove:
            line = [NSString stringWithFormat:@"CURSOR %.0f, %.0f", event.point.x, event.point.y];
            break;
        case NCLRKeyMouseEventLook:
            line = [NSString stringWithFormat:@"LOOK %+.1f, %+.1f", event.dx, event.dy];
            break;
        case NCLRKeyMouseEventScroll:
            line = [NSString stringWithFormat:@"WHEEL %+.1f, %+.1f", event.dx, event.dy];
            break;
        case NCLRKeyMouseEventKeyboard:
            line = @"KEYBOARD requested";
            break;
    }
    if (!line) return;
    [_hudLines addObject:line];
    while (_hudLines.count > 8) [_hudLines removeObjectAtIndex:0];
}

- (void)tick:(CADisplayLink *)link {
    (void)link;
    NSArray<NCLRKeyMouseEvent *> *events = [self.synth tick:CACurrentMediaTime()];
    if (events.count) [self emitEvents:events];
    if (self.synth.activeContactCount > 0 || self.debugHUD) [self setNeedsDisplay];
}

static NSUInteger NCLRTouchIdentifier(UITouch *touch) {
    return (NSUInteger)(uintptr_t)(__bridge void *)touch;
}

- (void)sendTouches:(NSSet<UITouch *> *)touches phase:(NCLRKeyMouseTouchPhase)phase {
    NSArray<UITouch *> *sorted = [touches.allObjects sortedArrayUsingComparator:^NSComparisonResult(UITouch *a, UITouch *b) {
        NSUInteger ai = NCLRTouchIdentifier(a), bi = NCLRTouchIdentifier(b);
        return ai < bi ? NSOrderedAscending : ai > bi ? NSOrderedDescending : NSOrderedSame;
    }];
    for (UITouch *touch in sorted) {
        [self sendTouchWithIdentifier:NCLRTouchIdentifier(touch)
                                phase:phase
                                point:[touch locationInView:self]
                                 time:CACurrentMediaTime()];
    }
}

- (NSArray<NCLRKeyMouseEvent *> *)sendTouchWithIdentifier:(NSUInteger)identifier
                                                     phase:(NCLRKeyMouseTouchPhase)phase
                                                     point:(CGPoint)point
                                                      time:(NSTimeInterval)time {
    NSArray<NCLRKeyMouseEvent *> *events = [self.synth touch:identifier phase:phase point:point time:time];
    [self emitEvents:events];
    [self setNeedsDisplay];
    return events;
}

- (void)touchesBegan:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    [self sendTouches:touches phase:NCLRKeyMouseTouchBegan];
}

- (void)touchesMoved:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    [self sendTouches:touches phase:NCLRKeyMouseTouchMoved];
}

- (void)touchesEnded:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    [self sendTouches:touches phase:NCLRKeyMouseTouchEnded];
}

- (void)touchesCancelled:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    [self sendTouches:touches phase:NCLRKeyMouseTouchCancelled];
}

- (void)drawRect:(CGRect)rect {
    (void)rect;
    CGContextRef context = UIGraphicsGetCurrentContext();
    if (!context) return;
    if (self.drawsControlChrome) {
        CGFloat shortSide = MIN(self.bounds.size.width, self.bounds.size.height);
        for (NSDictionary<NSString *, id> *control in self.synth.controls) {
            NSString *identifier = control[@"id"];
            NSValue *value = control[@"frame"];
            if (![identifier isKindOfClass:NSString.class] || ![value isKindOfClass:NSValue.class]) continue;
            CGRect frame = value.CGRectValue;
            BOOL move = [identifier isEqualToString:@"move"];
            UIBezierPath *shape = move
                ? [UIBezierPath bezierPathWithOvalInRect:frame]
                : [UIBezierPath bezierPathWithRoundedRect:frame cornerRadius:MIN(frame.size.width, frame.size.height) * 0.24];
            [[UIColor colorWithRed:0.05 green:0.10 blue:0.15 alpha:0.58] setFill];
            [shape fill];
            shape.lineWidth = 1.5;
            [[UIColor colorWithWhite:1.0 alpha:0.28] setStroke];
            [shape stroke];
            id labelValue = control[@"label"];
            NSString *label = [labelValue isKindOfClass:NSString.class] && [(NSString *)labelValue length] > 0
                ? (NSString *)labelValue : identifier.uppercaseString;
            CGFloat fontSize = MIN(MAX(MIN(frame.size.width, frame.size.height) * (move ? 0.13 : 0.24), 9.0), 16.0);
            NSDictionary<NSAttributedStringKey, id> *attrs = @{
                NSFontAttributeName: [UIFont systemFontOfSize:fontSize weight:UIFontWeightSemibold],
                NSForegroundColorAttributeName: [UIColor colorWithWhite:1.0 alpha:0.94],
            };
            CGSize textSize = [label sizeWithAttributes:attrs];
            [label drawInRect:CGRectMake(CGRectGetMidX(frame) - textSize.width / 2.0,
                                         CGRectGetMidY(frame) - textSize.height / 2.0,
                                         textSize.width, textSize.height)
               withAttributes:attrs];
            (void)shortSide;
        }
    }
    NSSet<NSString *> *pressed = self.synth.pressedControlIdentifiers;
    for (NSDictionary<NSString *, id> *control in self.synth.controls) {
        NSString *identifier = control[@"id"];
        NSValue *value = control[@"frame"];
        if (![identifier isKindOfClass:NSString.class] || ![value isKindOfClass:NSValue.class]) continue;
        if (![pressed containsObject:identifier]) continue;
        CGRect frame = value.CGRectValue;
        UIBezierPath *fill = [UIBezierPath bezierPathWithRoundedRect:frame cornerRadius:MIN(frame.size.width, frame.size.height) * 0.24];
        [[UIColor colorWithRed:0.28 green:0.72 blue:1.0 alpha:0.18] setFill];
        [fill fill];
        fill.lineWidth = 2.0;
        [[UIColor colorWithRed:0.45 green:0.85 blue:1.0 alpha:0.90] setStroke];
        [fill stroke];
    }
    CGPoint thumb = self.synth.joystickThumbPoint;
    if (!isnan(thumb.x) && !isnan(thumb.y)) {
        CGFloat radius = 22.0;
        UIBezierPath *knob = [UIBezierPath bezierPathWithOvalInRect:CGRectMake(thumb.x - radius, thumb.y - radius, radius * 2, radius * 2)];
        [[UIColor colorWithRed:0.32 green:0.82 blue:1.0 alpha:0.42] setFill];
        [knob fill];
        knob.lineWidth = 2.0;
        [[UIColor colorWithWhite:1.0 alpha:0.9] setStroke];
        [knob stroke];
    }
    if (self.debugHUD) {
        NSMutableParagraphStyle *paragraph = [NSMutableParagraphStyle new];
        paragraph.lineSpacing = 2.0;
        NSDictionary<NSAttributedStringKey, id> *attrs = @{
            NSFontAttributeName: [UIFont monospacedSystemFontOfSize:11 weight:UIFontWeightMedium],
            NSForegroundColorAttributeName: UIColor.whiteColor,
            NSParagraphStyleAttributeName: paragraph,
        };
        NSString *status = [NSString stringWithFormat:@"NATIVE KEY-MOUSE SYNTH  •  touches %lu",
                            (unsigned long)self.synth.activeContactCount];
        NSMutableString *text = [NSMutableString stringWithString:status];
        for (NSString *line in _hudLines) [text appendFormat:@"\n%@", line];
        NSShadow *shadow = [NSShadow new];
        shadow.shadowColor = [UIColor colorWithWhite:0 alpha:0.85];
        shadow.shadowBlurRadius = 3.0;
        shadow.shadowOffset = CGSizeMake(0, 1);
        NSMutableDictionary *shown = [attrs mutableCopy];
        shown[NSShadowAttributeName] = shadow;
        [text drawInRect:CGRectMake(14, 12, self.bounds.size.width - 28, 150) withAttributes:shown];
    }
}

@end
