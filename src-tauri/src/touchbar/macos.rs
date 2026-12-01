//! Public AppKit per-window provider. Tauri keeps ownership of its window and delegates.
use super::*;
use objc2::{define_class, msg_send, rc::Retained, sel, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSCustomTouchBarItem, NSLayoutConstraintOrientation,
    NSTouchBar, NSTouchBarItem, NSView, NSWindow,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSet, NSSize, NSString};
use std::cell::{Cell, RefCell};

struct Binding {
    button: Retained<NSButton>,
    action: ControlAction,
    generation: u64,
    revision: u64,
}
struct Ivars {
    handle: tauri::AppHandle,
    window: String,
    document: RefCell<Document>,
    display: RefCell<Presentation>,
    buttons: RefCell<Vec<Binding>>,
    laying_out: Cell<bool>,
}

define_class!(
    #[unsafe(super=NSView)]
    #[name="SoDeckTouchBarView"]
    #[thread_kind=MainThreadOnly]
    #[ivars=Ivars]
    struct BarView;
    unsafe impl NSObjectProtocol for BarView {}
    impl BarView {
        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_size(&self)->NSSize {NSSize::new(640.0,30.0)}
        #[unsafe(method(layout))]
        fn layout(&self){
            unsafe{let _:()=msg_send![super(self),layout];}
            self.render();
        }
        #[unsafe(method(pressed:))]
        fn pressed(&self,sender:&NSButton){
            let clicked=self.ivars().buttons.borrow().iter().find(|b|std::ptr::eq(&*b.button,sender)).map(|b|(b.action.clone(),b.generation,b.revision));
            let Some((action,generation,revision))=clicked else{return;};
            let handle=&self.ivars().handle;let window=&self.ivars().window;
            if !available(handle,window){return;}
            let service=handle.state::<TouchBar>();
            let Some(current)=service.document(window)else{return;};
            if current.generation!=generation||current.revision!=revision||!current.projection.as_ref().is_some_and(|p|p.enabled){return;}
            if let ControlAction::Host(action)=action{
                let returns_to_pages=matches!(action,Action::Workspace{..});
                if service.emit_action(handle,window,generation,revision,action).is_err(){service.refresh(handle,window);}
                else if returns_to_pages{let mut display=self.ivars().display.borrow_mut();display.servers=false;display.offset=0;display.reveal=true;drop(display);self.render();}
            }else{
                self.ivars().display.borrow_mut().activate(&action);self.render();
            }
        }
    }
);

impl BarView {
    fn new(
        handle: tauri::AppHandle,
        window: String,
        document: Document,
        mtm: objc2::MainThreadMarker,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            handle,
            window,
            document: RefCell::new(document),
            display: RefCell::new(Presentation::default()),
            buttons: RefCell::new(Vec::new()),
            laying_out: Cell::new(false),
        });
        unsafe {
            msg_send![super(this),initWithFrame:NSRect::new(NSPoint::new(0.0,0.0),NSSize::new(640.0,30.0))]
        }
    }
    fn render(&self) {
        if self.ivars().laying_out.replace(true) {
            return;
        }
        let document = self.ivars().document.borrow().clone();
        let Some(mut projection) = document.projection.clone() else {
            self.ivars().laying_out.set(false);
            return;
        };
        projection.enabled &= available(&self.ivars().handle, &self.ivars().window);
        let width = self.bounds().size.width.max(320.0);
        let controls = {
            let mut display = self.ivars().display.borrow_mut();
            display.update(&projection);
            display.controls(&projection, width)
        };
        let mut bindings = self.ivars().buttons.borrow_mut();
        let mut previous = std::mem::take(&mut *bindings);
        for control in &controls {
            if let Some(index) = previous.iter().position(|b| b.action == control.action) {
                bindings.push(previous.remove(index));
            } else {
                // A tracked native button never changes its logical target during a refresh.
                let button = unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &NSString::new(),
                        Some(self),
                        Some(sel!(pressed:)),
                        self.mtm(),
                    )
                };
                unsafe {
                    self.addSubview(&button);
                }
                bindings.push(Binding {
                    button,
                    action: control.action.clone(),
                    generation: document.generation,
                    revision: document.revision,
                });
            }
        }
        for old in previous {
            unsafe {
                old.button.setTarget(None);
            }
            old.button.removeFromSuperview();
        }
        let requested = controls.iter().map(|c| c.width).sum::<f64>()
            + (controls.len().saturating_sub(1) as f64) * 6.0;
        let scale = if requested > width {
            width / requested
        } else {
            1.0
        };
        let mut x = 0.0;
        for (binding, control) in bindings.iter_mut().zip(controls) {
            binding.action = control.action;
            binding.generation = document.generation;
            binding.revision = document.revision;
            binding.button.setTitle(&NSString::from_str(&control.title));
            binding.button.setEnabled(control.enabled);
            let selected = control.selected.then(NSColor::selectedControlColor);
            binding.button.setBezelColor(selected.as_deref());
            binding
                .button
                .setAccessibilityLabel(Some(&NSString::from_str(&control.title)));
            binding
                .button
                .setAccessibilityHelp(Some(&NSString::from_str(&control.detail)));
            binding.button.setAccessibilitySelected(control.selected);
            binding.button.setFrame(NSRect::new(
                NSPoint::new(x, 0.0),
                NSSize::new(control.width * scale, 30.0),
            ));
            x += (control.width + 6.0) * scale;
        }
        self.ivars().laying_out.set(false);
    }
}
struct Native {
    bar: Retained<NSTouchBar>,
    view: Retained<BarView>,
}
thread_local! {static WINDOWS:RefCell<HashMap<String,Native>>=RefCell::new(HashMap::new());}

fn available(handle: &tauri::AppHandle, label: &str) -> bool {
    let shell = handle.state::<crate::desktop_shell::DesktopShell>();
    !shell.native_interaction_blocked(label)
        && handle.get_webview_window(label).is_some_and(|w| {
            w.is_visible().unwrap_or(false)
                && !w.is_minimized().unwrap_or(true)
                && w.is_focused().unwrap_or(false)
        })
}
pub(super) fn update(handle: &tauri::AppHandle, label: &str) {
    let Some(window) = handle.get_webview_window(label) else {
        WINDOWS.with(|windows| {
            windows.borrow_mut().remove(label);
        });
        return;
    };
    let owner = handle.clone();
    let label = label.to_owned();
    let _ = window.with_webview(move |webview| {
        let Some(mtm) = objc2::MainThreadMarker::new() else {
            return;
        };
        // Borrow the Tauri window only for this main-thread callback.
        let Some(native) = (unsafe { webview.ns_window().cast::<NSWindow>().as_ref() }) else {
            return;
        };
        WINDOWS.with(|windows| {
            let mut windows = windows.borrow_mut();
            let document = owner.state::<TouchBar>().document(&label);
            let Some(document) = document.filter(|d| d.projection.is_some()) else {
                native.setTouchBar(None);
                windows.remove(&label);
                return;
            };
            let entry = windows.entry(label.clone()).or_insert_with(|| {
                let view = BarView::new(owner, label.clone(), document.clone(), mtm);
                view.setTranslatesAutoresizingMaskIntoConstraints(false);
                view.widthAnchor()
                    .constraintGreaterThanOrEqualToConstant(320.0)
                    .setActive(true);
                view.heightAnchor()
                    .constraintEqualToConstant(30.0)
                    .setActive(true);
                view.setContentHuggingPriority_forOrientation(
                    1.0,
                    NSLayoutConstraintOrientation::Horizontal,
                );
                view.setContentCompressionResistancePriority_forOrientation(
                    1.0,
                    NSLayoutConstraintOrientation::Horizontal,
                );
                let bar = NSTouchBar::new(mtm);
                let id = NSString::from_str("com.bgasol.sodeck.tab-navigation");
                let item =
                    NSCustomTouchBarItem::initWithIdentifier(NSCustomTouchBarItem::alloc(mtm), &id);
                item.setView(&view);
                let items: Vec<Retained<NSTouchBarItem>> = vec![item.into_super()];
                bar.setTemplateItems(&NSSet::from_retained_slice(&items));
                bar.setDefaultItemIdentifiers(&NSArray::from_retained_slice(&[id.clone()]));
                bar.setPrincipalItemIdentifier(Some(&id));
                native.setTouchBar(Some(&bar));
                Native { bar, view }
            });
            *entry.view.ivars().document.borrow_mut() = document;
            entry.view.render();
            entry.view.setNeedsLayout(true);
            entry.view.layoutSubtreeIfNeeded();
            let _ = &entry.bar;
        });
    });
}

/// Checks actual AppKit objects; this does not claim that physical touch input was tested.
pub(super) fn verify(handle: &tauri::AppHandle) -> Result<(), String> {
    let document = handle
        .state::<TouchBar>()
        .document("main")
        .ok_or("Touch Bar 主窗口文档未登记")?;
    if document.projection.is_none() {
        return Err("Touch Bar 宿主投影未就绪".into());
    }
    WINDOWS.with(|windows| {
        let windows = windows.borrow();
        let native = windows.get("main").ok_or("Touch Bar 原生提供者未建立")?;
        if native
            .bar
            .itemForIdentifier(&NSString::from_str("com.bgasol.sodeck.tab-navigation"))
            .is_none()
        {
            return Err("Touch Bar 原生条目不存在".into());
        }
        native.view.render();
        let bindings = native.view.ivars().buttons.borrow();
        if bindings.len() < 2 {
            return Err("Touch Bar 导航控件未建立".into());
        }
        let width = native.view.bounds().size.width;
        let mut edge = 0.0;
        for binding in bindings.iter() {
            let rect = binding.button.frame();
            if rect.origin.x < edge - 0.5
                || rect.origin.x + rect.size.width > width + 0.5
                || rect.size.width <= 0.0
            {
                return Err("Touch Bar 原生控件重叠或超出布局".into());
            }
            edge = rect.origin.x + rect.size.width;
        }
        println!(
            "Touch Bar AppKit provider: {} controls, {:.1}pt; physical touch not tested",
            bindings.len(),
            width
        );
        Ok(())
    })
}
