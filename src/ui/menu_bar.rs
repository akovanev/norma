//! The menu bar drawn inside the window, on systems without a global one.

use gpui::{
    ClickEvent, Context, Div, OwnedMenu, OwnedMenuItem, SharedString, deferred, div, prelude::*, px,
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
                        ..
                    } => {
                        let action = action.boxed_clone();
                        // An item that is on or off shows a tick when on.
                        let name = if *checked {
                            format!("✓ {name}")
                        } else {
                            name.to_string()
                        };
                        div()
                            .id(("menu-item", index))
                            .px_3()
                            .py_1()
                            .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.open_menu = None;
                                cx.notify();
                                window.dispatch_action(action.boxed_clone(), cx);
                            }))
                            .child(SharedString::from(name))
                            .into_any_element()
                    }
                    // Submenus are not needed yet; draw anything else as a divider.
                    _ => div().my_1().h(px(1.)).bg(theme.border).into_any_element(),
                }
            }))
    }
}
