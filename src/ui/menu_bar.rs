//! The menu bar drawn inside the window, on systems without a global one.

use gpui::{
    Action, AnyElement, App, ClickEvent, Context, Div, ElementId, KeyContext, OwnedMenu,
    OwnedMenuItem, SharedString, Stateful, deferred, div, prelude::*, px,
};

use super::{layout::MENU_BAR_HEIGHT, theme::theme, workspace::Workspace};

impl Workspace {
    pub(crate) fn render_menu_bar(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let menus = cx.get_menus().unwrap_or_default();
        div()
            .h(px(MENU_BAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .px_1()
            .bg(theme.sidebar)
            .border_b_1()
            .border_color(theme.border)
            .children(menus.into_iter().enumerate().map(|(index, menu)| {
                let open = self.open_menu() == Some(index);
                div()
                    .relative()
                    .child(
                        div()
                            .id(("menu", index))
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .hover(|style| style.bg(theme.hover))
                            .when(open, |title| title.bg(theme.selected))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.open_menu = Some(index);
                                cx.notify();
                            }))
                            .child(menu.name.clone()),
                    )
                    .when(open, |wrapper| {
                        wrapper.child(deferred(self.render_menu_items(&menu, cx)).with_priority(1))
                    })
            }))
    }

    fn render_menu_items(&self, menu: &OwnedMenu, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        div()
            .absolute()
            .top(px(MENU_BAR_HEIGHT - 4.))
            .left_0()
            .min_w(px(200.))
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .shadow_md()
            .occlude()
            .children(menu.items.iter().enumerate().map(|(index, item)| {
                match item {
                    OwnedMenuItem::Action {
                        name,
                        action,
                        checked,
                        disabled,
                        ..
                    } => self
                        .render_menu_item(
                            ("menu-item", index).into(),
                            name,
                            action.as_ref(),
                            *checked,
                            *disabled,
                            false,
                            cx,
                        )
                        .into_any_element(),
                    // A submenu is drawn in place, under its name, its
                    // items set in.
                    OwnedMenuItem::Submenu(submenu) => div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px_3()
                                .py_1()
                                .text_color(theme.text_muted)
                                .child(submenu.name.clone()),
                        )
                        .children(submenu.items.iter().enumerate().map(|(inner, item)| {
                            match item {
                                OwnedMenuItem::Action {
                                    name,
                                    action,
                                    checked,
                                    disabled,
                                    ..
                                } => self
                                    .render_menu_item(
                                        SharedString::from(format!("menu-item-{index}-{inner}"))
                                            .into(),
                                        name,
                                        action.as_ref(),
                                        *checked,
                                        *disabled || submenu.disabled,
                                        true,
                                        cx,
                                    )
                                    .into_any_element(),
                                _ => divider(),
                            }
                        }))
                        .into_any_element(),
                    _ => divider(),
                }
            }))
    }

    /// One item of a menu, which does its action when clicked unless it is
    /// `disabled`.
    #[allow(clippy::too_many_arguments)]
    fn render_menu_item(
        &self,
        id: ElementId,
        name: &str,
        action: &dyn Action,
        checked: bool,
        disabled: bool,
        set_in: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme();
        let action = action.boxed_clone();
        // An item that is on or off shows a tick when on.
        let name = if checked {
            format!("✓ {name}")
        } else {
            name.to_string()
        };
        let keys = shortcut_of(action.as_ref(), cx);
        let item = div()
            .id(id)
            .px_3()
            .py_1()
            .flex()
            .gap_6()
            .when(set_in, |item| item.pl_6().max_w(px(480.)).truncate())
            .child(div().flex_1().child(SharedString::from(name)))
            .children(keys.map(|keys| {
                div()
                    .flex_none()
                    .text_color(theme.text_muted)
                    .child(SharedString::from(keys))
            }));
        if disabled {
            return item.text_color(theme.text_muted);
        }
        item.hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.open_menu = None;
                cx.notify();
                window.dispatch_action(action.boxed_clone(), cx);
            }))
    }
}

/// A line between groups of items, and what is drawn for anything else.
fn divider() -> AnyElement {
    div().my_1().h(px(1.)).bg(theme().border).into_any_element()
}

/// The keys that do `action`, as a menu says them, or none: the binding
/// macOS's own menus show (the first that works with no context, or in
/// the editor; else the first), written as this system writes keys.
pub(crate) fn shortcut_of(action: &dyn Action, cx: &App) -> Option<String> {
    let os = cx.platform_info().os;
    let mut context = KeyContext::new_with_defaults(os);
    for name in ["Workspace", "Pane", "Editor"] {
        context.add(name);
    }
    let contexts = [context];
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let mut bindings = keymap.bindings_for_action(action).peekable();
    let first = bindings.peek().cloned();
    let binding = bindings
        .find(|binding| {
            binding
                .predicate()
                .is_none_or(|predicate| predicate.eval(&contexts))
        })
        .or(first)?;
    Some(
        binding
            .keystrokes()
            .iter()
            .map(|keystroke| keystroke.display(os).to_string())
            .collect::<Vec<_>>()
            .join(" "),
    )
}
