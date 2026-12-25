// Trusted wrapper in a disposable, independent helper. An untrusted iframe
// cannot invoke the bridge merely by guessing a script message handler name.
#import <AppKit/AppKit.h>
#import <dispatch/dispatch.h>
#import <WebKit/WebKit.h>
#include "host.h"

@interface VDRestrictedWebView : WKWebView
@end
@implementation VDRestrictedWebView
- (void)rightMouseDown:(NSEvent *)event { (void)event; }
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    (void)sender;
    return NSDragOperationNone;
}
- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)sender {
    (void)sender;
    return NSDragOperationNone;
}
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    (void)sender;
    return NO;
}
@end

// Only loadHTMLString may create the top-level document. In particular
// about:srcdoc is an iframe URL, never another trusted main page.
static BOOL internalDocument(NSString *url, BOOL main, BOOL committed) {
    if (main) return !committed && [url isEqualToString:@"about:blank"];
    return [url isEqualToString:@"about:srcdoc"] || [url isEqualToString:@"about:blank"];
}

@interface VDExtensionWindow : NSObject <NSWindowDelegate, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler>
@property(nonatomic,strong) NSWindow *window;
@property(nonatomic,strong) WKWebView *view;
@property(nonatomic,copy) NSString *trusted;
@property(nonatomic,assign) BOOL committed;
@property(nonatomic,assign) vd_next_fn next;
@property(nonatomic,assign) vd_release_fn releaseMessage;
@property(nonatomic,assign) vd_event_fn notify;
@end

@implementation VDExtensionWindow
- (void)start:(NSString *)rules directory:(NSURL *)directory {
    if (@available(macOS 10.13, *)) {
        // A separate store per grant avoids concurrent compilation under a
        // shared identifier and leaves no rules in the main app's profile.
        WKContentRuleListStore *store = [WKContentRuleListStore storeWithURL:directory];
        if (!store) exit(1);
        [store
            compileContentRuleListForIdentifier:@"app.videron.extension.offline"
            encodedContentRuleList:rules completionHandler:^(WKContentRuleList *list, NSError *error) {
                if (!list || error) exit(1);
                WKWebViewConfiguration *config = [WKWebViewConfiguration new];
                config.websiteDataStore = [WKWebsiteDataStore nonPersistentDataStore];
                config.preferences.javaScriptCanOpenWindowsAutomatically = NO;
                [config.userContentController addContentRuleList:list];
                [config.userContentController addScriptMessageHandler:self name:@"videron"];
                NSRect rect = NSMakeRect(0,0,820,570);
                self.view = [[VDRestrictedWebView alloc] initWithFrame:rect configuration:config];
                self.view.navigationDelegate = self;
                self.view.UIDelegate = self;
                self.view.allowsBackForwardNavigationGestures = NO;
                self.view.allowsLinkPreview = NO;
                [self.view unregisterDraggedTypes];
                self.window = [[NSWindow alloc] initWithContentRect:rect
                    styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskResizable
                    backing:NSBackingStoreBuffered defer:NO];
                self.window.title = @"Videron";
                self.window.restorable = NO;
                self.window.delegate = self;
                self.window.releasedWhenClosed = NO;
                self.window.contentView = self.view;
                if (![self.view loadHTMLString:self.trusted baseURL:nil]) exit(1);
                [self.window center];
                [self.window makeKeyAndOrderFront:nil];
                [NSApp activateIgnoringOtherApps:YES];
            }];
    } else {
        exit(1);
    }
}
- (void)pump {
    char *command = self.next();
    if (!command) return;
    NSString *source = [NSString stringWithUTF8String:command];
    self.releaseMessage(command);
    [self.view evaluateJavaScript:source completionHandler:^(id result, NSError *error) {
        (void)result;
        if (error) exit(1);
    }];
}
- (void)windowWillClose:(NSNotification *)note { (void)note; [NSApp stop:nil]; }
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)webView { exit(1); }
- (void)webView:(WKWebView *)view didCommitNavigation:(WKNavigation *)navigation {
    self.committed = YES;
}
- (void)webView:(WKWebView *)view didFailProvisionalNavigation:(WKNavigation *)navigation
      withError:(NSError *)error {
    if (!self.committed) exit(1);
}
- (void)webView:(WKWebView *)view didFailNavigation:(WKNavigation *)navigation
      withError:(NSError *)error { exit(1); }
- (void)userContentController:(WKUserContentController *)controller
      didReceiveScriptMessage:(WKScriptMessage *)message {
    if (!message.frameInfo.mainFrame || message.webView != self.view) return;
    if (![message.body isKindOfClass:[NSString class]]) exit(1);
    NSString *body = message.body;
    // 64 hex characters, colon and the protocol's 2 MiB maximum. Reject
    // oversize messages before generating a potentially large UTF-8 copy.
    if (body.length > 65 + 2 * 1024 * 1024 || !self.notify(body.UTF8String)) exit(1);
}
- (void)webView:(WKWebView *)view decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))answer {
    NSString *url = action.request.URL.absoluteString;
    BOOL allowed = view == self.view && action.targetFrame &&
                   internalDocument(url, action.targetFrame.mainFrame, self.committed);
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 110300
    if (@available(macOS 11.3, *)) {
        if (action.shouldPerformDownload) allowed = NO;
    }
#endif
    answer(allowed ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}
- (void)webView:(WKWebView *)view decidePolicyForNavigationResponse:(WKNavigationResponse *)response
    decisionHandler:(void (^)(WKNavigationResponsePolicy))answer {
    NSString *url = response.response.URL.absoluteString;
    BOOL allowed = view == self.view &&
                   internalDocument(url, response.forMainFrame, self.committed);
    answer(allowed ? WKNavigationResponsePolicyAllow : WKNavigationResponsePolicyCancel);
}
- (WKWebView *)webView:(WKWebView *)view createWebViewWithConfiguration:(WKWebViewConfiguration *)config
    forNavigationAction:(WKNavigationAction *)action windowFeatures:(WKWindowFeatures *)features {
    return nil;
}
- (void)webView:(WKWebView *)view runOpenPanelWithParameters:(WKOpenPanelParameters *)parameters
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(NSArray<NSURL *> *))answer {
    answer(nil);
}
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 120000
- (void)webView:(WKWebView *)view requestMediaCapturePermissionForOrigin:(WKSecurityOrigin *)origin
    initiatedByFrame:(WKFrameInfo *)frame type:(WKMediaCaptureType)type
    decisionHandler:(void (^)(WKPermissionDecision))answer API_AVAILABLE(macos(12.0)) {
    answer(WKPermissionDecisionDeny);
}
#endif
@end

static VDExtensionWindow *active;
void vd_ext_signal(void) {
    dispatch_async(dispatch_get_main_queue(), ^{ [active pump]; });
}

int vd_ext_run(const char *trusted, const char *rules, const char *directory,
               vd_next_fn next, vd_release_fn release, vd_event_fn event) {
    @autoreleasepool {
        NSURL *store = [NSURL fileURLWithFileSystemRepresentation:directory
                                                     isDirectory:YES relativeToURL:nil];
        if (!store) return 1;
        NSApplication *app = [NSApplication sharedApplication];
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        VDExtensionWindow *host = [VDExtensionWindow new];
        active = host;
        host.trusted = [NSString stringWithUTF8String:trusted];
        host.next = next;
        host.releaseMessage = release;
        host.notify = event;
        [host start:[NSString stringWithUTF8String:rules] directory:store];
        [app run];
    }
    return 0;
}
