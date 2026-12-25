// Called on the GPUI main thread only. No NSAttributedString HTML importer:
// loading markup in a renderer could initiate external resource requests.
#import <AppKit/AppKit.h>
#include <stdint.h>

typedef void (*Receive)(void *, const uint8_t *, size_t, const uint8_t *, size_t);

static NSPasteboardItem *makeItem(const void *plain, size_t plainSize, const void *html, size_t htmlSize) {
    NSPasteboardItem *item = [NSPasteboardItem new];
    NSString *text = [[NSString alloc] initWithBytes:plain length:plainSize encoding:NSUTF8StringEncoding];
    if (!text || ![item setString:text forType:NSPasteboardTypeString]) return nil;
    if (html) {
        NSData *data = [NSData dataWithBytes:html length:htmlSize];
        if (![item setData:data forType:NSPasteboardTypeHTML]) return nil;
    }
    return item;
}

static int publish(NSPasteboard *board, NSArray<NSPasteboardItem *> *items) {
    if (!board || !items.count) return 0;
    [board clearContents];
    return [board writeObjects:items];
}

static void readItem(NSPasteboard *board, NSInteger generation, size_t limit, void *target, Receive receive) {
    NSArray<NSPasteboardItem *> *items = board.pasteboardItems;
    if (items.count != 1) return;
    NSPasteboardItem *item = items.firstObject;
    NSArray<NSPasteboardType> *types = item.types;
    if (![types containsObject:NSPasteboardTypeHTML] ||
        [types containsObject:NSPasteboardTypeFileURL] ||
        [types containsObject:NSPasteboardTypePNG] ||
        [types containsObject:NSPasteboardTypeTIFF]) return;
    NSData *html = [item dataForType:NSPasteboardTypeHTML];
    if (!html.length || html.length > limit || generation != board.changeCount) return;
    // Do not request a generated alternative representation. Some apps
    // provide only HTML and the editor's inert parser derives the text.
    NSData *text = nil;
    if ([types containsObject:NSPasteboardTypeString]) {
        NSString *plain = [item stringForType:NSPasteboardTypeString];
        if (!plain || plain.length > limit) return;
        text = [plain dataUsingEncoding:NSUTF8StringEncoding];
        if (!text || text.length > limit) return;
    }
    if (generation == board.changeCount)
        receive(target, text.bytes, text.length, html.bytes, html.length);
}

// Pasteboard communication can raise an Objective-C exception. Do not
// propagate it through Rust or print data supplied by the clipboard owner.
int vd_pasteboard_write(const uint8_t *plain, size_t plainSize, const uint8_t *html, size_t htmlSize) {
    @autoreleasepool {
        @try {
            NSPasteboardItem *item = makeItem(plain, plainSize, html, htmlSize);
            return item && publish([NSPasteboard generalPasteboard], @[item]);
        } @catch (NSException *exception) {
            (void)exception;
            return 0;
        }
    }
}

void vd_pasteboard_read(size_t limit, void *target, Receive receive) {
    @autoreleasepool {
        @try {
            NSPasteboard *board = [NSPasteboard generalPasteboard];
            readItem(board, board.changeCount, limit, target, receive);
        } @catch (NSException *exception) {
            (void)exception;
        }
    }
}

// Exercise the production routines on a dedicated named pasteboard, never
// the general pasteboard. Nonzero modes simulate mixed or stale contents.
int vd_pasteboard_fixture(int mode, size_t limit, void *target, Receive receive) {
    @autoreleasepool {
        NSPasteboard *board = [NSPasteboard pasteboardWithUniqueName];
        if (!board) return 0;
        @try {
            const char text[] = "Тест";
            const char html[] = "<b>Тест</b>";
            NSPasteboardItem *item = makeItem(text, sizeof(text)-1, html, sizeof(html)-1);
            if (!item) return 0;
            if (mode == 1 && ![item setString:@"file:///unused-fixture" forType:NSPasteboardTypeFileURL])
                return 0;
            NSArray *items = @[item];
            if (mode == 2) {
                NSPasteboardItem *second = [NSPasteboardItem new];
                if (![second setString:@"other" forType:NSPasteboardTypeString]) return 0;
                items = @[item, second];
            }
            if (!publish(board, items)) return 0;
            NSInteger generation = board.changeCount;
            if (mode == 3) {
                NSPasteboardItem *next = makeItem(text, sizeof(text)-1, html, sizeof(html)-1);
                if (!next || !publish(board, @[next])) return 0;
            }
            readItem(board, generation, limit, target, receive);
            return 1;
        } @finally {
            [board releaseGlobally];
        }
    }
}
