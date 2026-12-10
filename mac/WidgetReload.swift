// Asks WidgetKit to draw the Mac's widgets again after the app wrote a new
// summary for them (src/app/widget_feed.rs). WidgetCenter has no C or
// Objective-C face, so scripts/bundle.sh builds this into
// Workboard.app/Contents/Frameworks/libWorkboardWidgetCenter.dylib and the
// app looks up `wb_reload_widgets` there when it first needs it.

import WidgetKit

@_cdecl("wb_reload_widgets")
public func wbReloadWidgets() {
    WidgetCenter.shared.reloadAllTimelines()
}
