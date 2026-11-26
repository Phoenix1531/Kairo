# A GTK 4 text view with a few lines, for the feedback and voice scenarios.
import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gtk


def activate(app):
    win = Gtk.ApplicationWindow(application=app, title='Feedback test',
                                default_width=700, default_height=400)
    view = Gtk.TextView(monospace=True, top_margin=20, left_margin=20)
    view.get_buffer().set_text('Copy me please\nSecond line of text\n\nPaste below:\n')
    # Each change, on one line, so a scenario can check what was typed.
    buffer = view.get_buffer()
    buffer.connect('changed', lambda b: print('TEXT ' + b.get_text(b.get_start_iter(), b.get_end_iter(), False).replace('\n', ' | '), flush=True))
    win.set_child(view)
    win.present()
    view.grab_focus()


app = Gtk.Application(application_id='dev.kairo.FeedbackTest')
app.connect('activate', activate)
app.run()
