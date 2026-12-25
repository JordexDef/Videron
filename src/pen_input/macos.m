// Window-local tablet points and direct contacts only. AppKit still manages
// indirect trackpad gestures, including GPUI magnification and scrolling.
#import <AppKit/AppKit.h>
#include <stdbool.h>
#include <stdint.h>

typedef bool (*Contact)(void *, uint32_t, uint8_t, bool, float, float, float);

@interface VDContacts : NSObject
@property(nonatomic, weak) NSView *view;
@property(nonatomic, strong) id monitor;
@property(nonatomic, strong) id resign;
@property(nonatomic) NSTouchTypeMask allowed;
@property(nonatomic) BOOL pen;
@property(nonatomic, strong) NSMutableDictionary<id<NSCopying>, NSNumber *> *contacts;
@property(nonatomic) uint32_t next;
@end
@implementation VDContacts
@end

static NSPoint physical(NSView *view, NSPoint p) {
    NSRect b = [view convertRectToBacking:view.bounds];
    NSPoint at = [view convertPointToBacking:p];
    return NSMakePoint(at.x - NSMinX(b), view.isFlipped ? at.y - NSMinY(b) : NSMaxY(b) - at.y);
}

void *vd_contact_install(void *raw, void *ctx, Contact send) {
    NSView *view = (__bridge NSView *)raw;
    if (!view.window || !NSThread.isMainThread) return NULL;
    VDContacts *bridge = [VDContacts new];
    bridge.view = view;
    bridge.allowed = view.allowedTouchTypes;
    bridge.contacts = [NSMutableDictionary dictionary];
    view.allowedTouchTypes |= NSTouchTypeMaskDirect;
    __weak VDContacts *weak = bridge;
    NSEventMask mask = NSEventMaskLeftMouseDown | NSEventMaskLeftMouseDragged |
        NSEventMaskLeftMouseUp | NSEventMaskTabletPoint | NSEventMaskDirectTouch;
    bridge.monitor = [NSEvent addLocalMonitorForEventsMatchingMask:mask handler:^NSEvent *(NSEvent *e) {
        VDContacts *b = weak;
        NSView *target = b.view;
        if (!target.window || e.window != target.window || !e.window.isKeyWindow) return e;
        if (e.type == NSEventTypeDirectTouch) {
            BOOL consumed = NO;
            for (NSTouch *touch in [e touchesMatchingPhase:NSTouchPhaseAny inView:target]) {
                if (touch.type != NSTouchTypeDirect) continue;
                uint8_t phase;
                switch (touch.phase) {
                    case NSTouchPhaseBegan: phase = 0; break;
                    case NSTouchPhaseMoved: phase = 1; break;
                    case NSTouchPhaseEnded: phase = 2; break;
                    case NSTouchPhaseCancelled: phase = 3; break;
                    default: continue;
                }
                NSNumber *key = b.contacts[touch.identity];
                if (!phase) {
                    b.next += 1;
                    key = @(b.next);
                }
                if (!key) continue;
                NSPoint at = physical(target, [touch locationInView:target]);
                if (send(ctx, key.unsignedIntValue, phase, false, at.x, at.y, 0)) {
                    if (!phase) b.contacts[touch.identity] = key;
                    consumed = YES;
                }
                if (phase >= 2) [b.contacts removeObjectForKey:touch.identity];
            }
            return consumed ? nil : e;
        }
        BOOL down = e.type == NSEventTypeLeftMouseDown;
        BOOL up = e.type == NSEventTypeLeftMouseUp;
        if (down && e.subtype != NSEventSubtypeTabletPoint) return e;
        if (!down && !b.pen) return e;
        NSPoint at = physical(target, [target convertPoint:e.locationInWindow fromView:nil]);
        BOOL handled = send(ctx, 0, down ? 0 : (up ? 2 : 1), true, at.x, at.y, e.pressure);
        b.pen = handled && !up;
        return handled ? nil : e;
    }];
    if (!bridge.monitor) {
        view.allowedTouchTypes = bridge.allowed;
        return NULL;
    }
    bridge.resign = [NSNotificationCenter.defaultCenter
        addObserverForName:NSWindowDidResignKeyNotification object:view.window queue:nil
        usingBlock:^(NSNotification *note) {
            (void)note;
            VDContacts *b = weak;
            if (b.pen) send(ctx, 0, 3, true, 0, 0, 0);
            b.pen = NO;
            for (NSNumber *key in b.contacts.allValues) {
                send(ctx, key.unsignedIntValue, 3, false, 0, 0, 0);
            }
            [b.contacts removeAllObjects];
        }];
    return (__bridge_retained void *)bridge;
}

void vd_contact_remove(void *token) {
    VDContacts *bridge = (__bridge_transfer VDContacts *)token;
    [NSEvent removeMonitor:bridge.monitor];
    [NSNotificationCenter.defaultCenter removeObserver:bridge.resign];
    bridge.view.allowedTouchTypes = bridge.allowed;
}
