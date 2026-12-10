use std::fmt::{Debug, Write as _};

use console::style;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id};
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

use crate::ui::style::labelled;
use crate::ui::{Label, TASK_SPAN, print, print_in_task};

/// A tracing layer that writes log events in the format of the UI.
///
/// Events in the span of a task are added to the log of the task, instead of printed at the top.
pub struct Layer;

struct TaskId(u64);

impl<S> tracing_subscriber::Layer<S> for Layer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        if attrs.metadata().name() != TASK_SPAN {
            return;
        }

        let mut visitor = TaskIdVisitor(None);
        attrs.record(&mut visitor);

        if let (Some(task_id), Some(span)) = (visitor.0, ctx.span(id)) {
            span.extensions_mut().insert(TaskId(task_id));
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);

        let label = Label::from(*event.metadata().level());
        let task_id = ctx.event_scope(event).and_then(|mut scope| {
            scope.find_map(|span| span.extensions().get::<TaskId>().map(|t| t.0))
        });

        match task_id {
            Some(id) => {
                let important = matches!(label, Label::Warn | Label::Error);
                for line in visitor.message.lines() {
                    print_in_task(id, &format!("{label} {line}"), important);
                }
            }
            _ => print(&labelled(label, &visitor.message)),
        }
    }
}

struct TaskIdVisitor(Option<u64>);

impl Visit for TaskIdVisitor {
    fn record_u64(&mut self, field: &Field, value: u64) {
        if field.name() == "task_id" {
            self.0 = Some(value);
        }
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn Debug) {}
}

#[derive(Default)]
struct MessageVisitor {
    message: String,
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            // Put the message before any other fields.
            self.message.insert_str(0, &format!("{value:?}"));
        } else {
            let _ = write!(
                self.message,
                " {}={value:?}",
                style(field.name()).for_stderr().italic(),
            );
        }
    }
}
