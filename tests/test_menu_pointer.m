// Host (macOS) regression tests for the native menu pointer core. These
// mirror the engine's `ios_menu_pointer` tests: relative drag and tap, the
// one-time right click, two-finger wheel, geometry, and the launcher's own
// pair places.
#import "NCLRMenuPointerSynth.h"
#import "NCLRCGPointShim.h"
#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>

static int Checks = 0;
static void Check(BOOL condition, NSString *label) {
    Checks++;
    if (!condition) {
        fprintf(stderr, "FAIL %s\n", label.UTF8String);
        exit(1);
    }
}

static void CheckRect(CGRect rect, CGFloat x, CGFloat y, CGFloat w, CGFloat h, NSString *label) {
    Check(fabs(rect.origin.x - x) < 0.001 && fabs(rect.origin.y - y) < 0.001 &&
          fabs(rect.size.width - w) < 0.001 && fabs(rect.size.height - h) < 0.001, label);
}

/// The shared shape: a 300x200 viewport, speed 2, cursor parked at (50, 50).
static NCLRMenuPointerSynth *Synth(void) {
    NCLRMenuPointerSynth *p = [[NCLRMenuPointerSynth alloc] init];
    p.viewport = CGSizeMake(300, 200);
    p.speed = 2.0;
    p.cursor = CGPointMake(50, 50);
    p.cursorValid = YES;
    return p;
}

static NSArray<NCLRMenuPointerAction *> *Event(NCLRMenuPointerSynth *p, NSUInteger id,
                                               NCLRMenuPointerPhase phase, CGPoint at,
                                               NSTimeInterval time) {
    return [p touch:id phase:phase point:at time:time];
}

static NCLRMenuPointerAction *Single(NSArray<NCLRMenuPointerAction *> *actions,
                                     NCLRMenuPointerActionType type, NSString *label) {
    Check(actions.count == 1, label);
    NCLRMenuPointerAction *action = actions.firstObject;
    Check(action.type == type, label);
    return action;
}

int main(void) {
    @autoreleasepool {
        // Relative drag and tap.
        {
            NCLRMenuPointerSynth *p = Synth();
            Event(p, 0, NCLRMenuPointerPhaseStart, CGPointMake(10, 10), 0);
            NCLRMenuPointerAction *cursor = Single(
                Event(p, 0, NCLRMenuPointerPhaseMove, CGPointMake(20, 15), 0),
                NCLRMenuPointerActionCursor, @"drag moves the cursor");
            Check(cursor.point.x == 70 && cursor.point.y == 60, @"drag moves the cursor");
            Check(Event(p, 0, NCLRMenuPointerPhaseEnd, CGPointMake(20, 15), 0).count == 0,
                  @"a drag's end clicks nothing");
            Event(p, 1, NCLRMenuPointerPhaseStart, CGPointMake(10, 10), 0);
            NSArray<NCLRMenuPointerAction *> *tap =
                Event(p, 1, NCLRMenuPointerPhaseEnd, CGPointMake(10, 10), 0);
            Check(tap.count == 2, @"a tap clicks");
            Check(tap[0].type == NCLRMenuPointerActionButton && tap[0].button == 0 && tap[0].down,
                  @"a short tap is a left click");
            Check(tap[1].type == NCLRMenuPointerActionButton && tap[1].button == 0 && !tap[1].down,
                  @"a short tap releases");
        }
        // The one-time right click and cancel.
        {
            NCLRMenuPointerSynth *p = Synth();
            Event(p, 1, NCLRMenuPointerPhaseStart, CGPointMake(10, 10), 0);
            NSArray<NCLRMenuPointerAction *> *right =
                [p tick:0.501];
            Check(right.count == 2 && right[0].button == 1 && right[0].down,
                  @"a resting finger right-clicks once");
            Check(Event(p, 1, NCLRMenuPointerPhaseEnd, CGPointMake(10, 10), 1.0).count == 0,
                  @"the release after the tick says nothing");
            Event(p, 2, NCLRMenuPointerPhaseStart, CGPointMake(10, 10), 1.0);
            Check(Event(p, 2, NCLRMenuPointerPhaseCancel, CGPointMake(10, 10), 1.0).count == 0,
                  @"a cancelled finger clicks nothing");
        }
        // Two fingers scroll without clicking.
        {
            NCLRMenuPointerSynth *p = Synth();
            Event(p, 1, NCLRMenuPointerPhaseStart, CGPointMake(10, 10), 0);
            Event(p, 2, NCLRMenuPointerPhaseStart, CGPointMake(20, 20), 0);
            NCLRMenuPointerAction *wheel = Single(
                Event(p, 2, NCLRMenuPointerPhaseMove, CGPointMake(20, 38), 0),
                NCLRMenuPointerActionWheel, @"the second finger wheels");
            Check(wheel.lines == -2.0, @"wheel lines match the drag");
            Check(Event(p, 2, NCLRMenuPointerPhaseEnd, CGPointMake(20, 38), 0).count == 0,
                  @"the wheel finger ends silently");
            Check(Event(p, 1, NCLRMenuPointerPhaseEnd, CGPointMake(10, 10), 0).count == 0,
                  @"the owner finger dragged, so it clicks nothing");
        }
        // A second finger on a held button is swallowed.
        {
            NCLRMenuPointerSynth *p = Synth();
            CGRect left = p.leftButtonFrame;
            CGPoint centre = CGPointMake(CGRectGetMidX(left), CGRectGetMidY(left));
            NSArray<NCLRMenuPointerAction *> *down =
                Event(p, 1, NCLRMenuPointerPhaseStart, centre, 0);
            Check(down.count == 1 && down[0].button == 0 && down[0].down,
                  @"a touch on L holds the left button");
            Check(Event(p, 2, NCLRMenuPointerPhaseStart, centre, 0).count == 0,
                  @"a second finger on the held button says nothing");
            NSArray<NCLRMenuPointerAction *> *up =
                Event(p, 1, NCLRMenuPointerPhaseEnd, centre, 0);
            Check(up.count == 1 && up[0].button == 0 && !up[0].down,
                  @"releasing the finger releases the button");
        }
        // Geometry: the default pair's place and the launcher's own places.
        {
            NCLRMenuPointerSynth *p = Synth();
            // side = min(24, 200/4).max(16) = 24; pair width = 56.
            CheckRect(p.leftButtonFrame, 236, 84, 24, 24, @"default L frame");
            CheckRect(p.rightButtonFrame, 268, 84, 24, 24, @"default R frame");
            p.leftCentre = [NSValue valueWithCGPoint:CGPointMake(0.5, 0.5)];
            p.rightCentre = [NSValue valueWithCGPoint:CGPointMake(0.25, 0.25)];
            CheckRect(p.leftButtonFrame, 138, 88, 24, 24, @"L keeps the launcher's place");
            CheckRect(p.rightButtonFrame, 63, 38, 24, 24, @"R keeps the launcher's place");
        }
        // A saved place and the size multiplier shape the default pair.
        {
            NCLRMenuPointerSynth *p = Synth();
            p.offset = [NSValue valueWithCGPoint:CGPointMake(0.1, 0.2)];
            p.pairScale = 2.0;
            CheckRect(p.leftButtonFrame, 30, 40, 48, 48, @"saved place at double size");
            CheckRect(p.rightButtonFrame, 86, 40, 48, 48, @"R follows at double size");
            // The pair is kept whole on screen even for a wild saved place.
            p.offset = [NSValue valueWithCGPoint:CGPointMake(9.0, 9.0)];
            CheckRect(p.leftButtonFrame, 194, 150, 48, 48, @"a wild place is clamped on screen");
        }
        // The cursor starts at the viewport centre when the host gave none.
        {
            NCLRMenuPointerSynth *p = Synth();
            p.cursorValid = NO;
            Event(p, 0, NCLRMenuPointerPhaseStart, CGPointMake(10, 10), 0);
            NCLRMenuPointerAction *cursor = Single(
                Event(p, 0, NCLRMenuPointerPhaseMove, CGPointMake(11, 10), 0),
                NCLRMenuPointerActionCursor, @"first drag from the centre");
            Check(cursor.point.x == 152 && cursor.point.y == 100,
                  @"first drag moves from the viewport centre");
        }
        // Reset releases held buttons and keeps the pair's place.
        {
            NCLRMenuPointerSynth *p = Synth();
            CGRect right = p.rightButtonFrame;
            CGPoint centre = CGPointMake(CGRectGetMidX(right), CGRectGetMidY(right));
            Event(p, 1, NCLRMenuPointerPhaseStart, centre, 0);
            NSArray<NCLRMenuPointerAction *> *released = [p reset];
            Check(released.count == 1 && released[0].button == 1 && !released[0].down,
                  @"reset releases the held button");
            Check([p reset].count == 0, @"reset is safe to call twice");
            CGRect after = p.rightButtonFrame;
            Check(CGRectEqualToRect(right, after), @"reset keeps the pair's place");
        }
        // Wheel travel is independent of the pointer speed.
        {
            NCLRMenuPointerSynth *p = Synth();
            p.speed = 10.0;
            Event(p, 1, NCLRMenuPointerPhaseStart, CGPointMake(10, 10), 0);
            Event(p, 2, NCLRMenuPointerPhaseStart, CGPointMake(20, 20), 0);
            NCLRMenuPointerAction *wheel = Single(
                Event(p, 2, NCLRMenuPointerPhaseMove, CGPointMake(20, 29), 0),
                NCLRMenuPointerActionWheel, @"wheel at speed 10");
            Check(wheel.lines == -1.0, @"wheel lines ignore the pointer speed");
        }
        // RML double tap followed by a held drag keeps the left button down.
        {
            NCLRMenuPointerSynth *p = Synth();
            Event(p, 1, NCLRMenuPointerPhaseStart, CGPointMake(10, 10), 0);
            NSArray<NCLRMenuPointerAction *> *tap =
                Event(p, 1, NCLRMenuPointerPhaseEnd, CGPointMake(10, 10), 0.1);
            Check(tap.count == 2 && tap[0].button == 0 && tap[0].down, @"first tap clicks");
            NSArray<NCLRMenuPointerAction *> *held =
                Event(p, 2, NCLRMenuPointerPhaseStart, CGPointMake(14, 12), 0.25);
            Check(held.count == 1 && held[0].button == 0 && held[0].down,
                  @"the double tap presses the left button");
            NCLRMenuPointerAction *cursor = Single(
                Event(p, 2, NCLRMenuPointerPhaseMove, CGPointMake(24, 12), 0.30),
                NCLRMenuPointerActionCursor, @"the double tap drag moves the cursor");
            Check(cursor.point.x == 70 && cursor.point.y == 50,
                  @"the double tap drag moves from the cursor");
            NSArray<NCLRMenuPointerAction *> *release =
                Event(p, 2, NCLRMenuPointerPhaseEnd, CGPointMake(24, 12), 0.35);
            Check(release.count == 1 && release[0].button == 0 && !release[0].down,
                  @"the double tap drag releases without a trailing click");
            Check([p tick:1.0].count == 0, @"a held drag never right-clicks");
        }
        // A delayed second tap is a normal tap, not a held drag.
        {
            NCLRMenuPointerSynth *p = Synth();
            Event(p, 1, NCLRMenuPointerPhaseStart, CGPointMake(10, 10), 0);
            Event(p, 1, NCLRMenuPointerPhaseEnd, CGPointMake(10, 10), 0.1);
            Check(Event(p, 2, NCLRMenuPointerPhaseStart, CGPointMake(10, 10), 0.5).count == 0,
                  @"a tap outside the double-tap window does not hold");
            NSArray<NCLRMenuPointerAction *> *tap =
                Event(p, 2, NCLRMenuPointerPhaseEnd, CGPointMake(10, 10), 0.55);
            Check(tap.count == 2 && tap[0].down && tap[1].button == 0 && !tap[1].down,
                  @"a delayed second tap is an ordinary click");
        }
        // RML two-finger tap right-clicks once without a left click.
        {
            NCLRMenuPointerSynth *p = Synth();
            Event(p, 1, NCLRMenuPointerPhaseStart, CGPointMake(10, 10), 0);
            Event(p, 2, NCLRMenuPointerPhaseStart, CGPointMake(20, 20), 0.05);
            NSArray<NCLRMenuPointerAction *> *right =
                Event(p, 2, NCLRMenuPointerPhaseEnd, CGPointMake(20, 20), 0.15);
            Check(right.count == 2 && right[0].button == 1 && right[0].down
                  && right[1].button == 1 && !right[1].down,
                  @"a two-finger tap right-clicks");
            Check(Event(p, 1, NCLRMenuPointerPhaseEnd, CGPointMake(10, 10), 0.20).count == 0,
                  @"the owner finger adds no left click");
        }
        fprintf(stdout, "PASSED %d checks\n", Checks);
    }
    return 0;
}
