// Desktop Cube: switching workspaces turns a cube with a workspace on each
// side, and the Activities overview folds them around one. Follows kairod's
// DesktopCube property. GNOME does the switching; this only changes how its
// workspace animation and overview lay the workspaces out.

import Clutter from 'gi://Clutter';
import GObject from 'gi://GObject';
import Graphene from 'gi://Graphene';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {MonitorGroup} from 'resource:///org/gnome/shell/ui/workspaceAnimation.js';
import {WorkspacesView} from 'resource:///org/gnome/shell/ui/workspacesView.js';

const DEGREES = Math.PI / 180;
// How far the eye is from the screen, in widths of a side.
const EYE = 2;
// How far the cube backs away in the middle of a turn, so its edge stays
// behind the screen and you see it whole.
const BACK = 0.45;
// In the overview the sides are at 45 degrees, to see the next ones as well,
// with a little space between.
const OVERVIEW_ANGLE = 45 * DEGREES;
const OVERVIEW_APART = 0.06;
// workspacesView.js' fit mode for the window picker; 1 is the app grid's.
const SINGLE = 0;

/**
 * One side of a prism, turned `angle` from facing you: the matrix for an
 * actor of this size, or null if you'd see it from behind. `back` moves the
 * whole prism away; `shift` moves the result sideways.
 *
 * The matrix holds the perspective itself. Clutter's own is centered on all
 * the monitors together, which would shear the cube on each of them.
 */
export function prismSide(width, height, angle, {step, apart = 0, back = 0, shift = 0}) {
    const eye = EYE * width;
    const [sin, cos] = [Math.sin(angle), Math.cos(angle)];
    const [cx, cy] = [width / 2, height / 2];
    // From the middle of the prism to each side.
    const depth = cx / Math.tan(step / 2) + apart * width;
    if (cos * (eye + depth + back * width) <= depth)
        return null;
    // A point's distance divides everything: w = base + x * sin / eye.
    const base = 1 - (cx * sin + depth * (cos - 1) - back * width) / eye;
    const perX = sin / eye;
    const matrix = new Graphene.Matrix();
    matrix.init_from_float([
        cos + (cx + shift) * perX, cy * perX, 0, perX,
        0, 1, 0, 0,
        0, 0, 1, 0,
        depth * sin - cx * cos + (cx + shift) * base, cy * (base - 1), 0, base,
    ]);
    return matrix;
}

// Gives an overview workspace its side's matrix, or with null, GNOME's own
// layout. That scales it around its middle; the matrix starts at the corner.
function setSide(workspace, matrix) {
    const pivot = matrix ? 0 : 0.5;
    workspace.set_pivot_point(pivot, pivot);
    workspace.set_transform(matrix);
}

const horizontal = () => global.workspace_manager.layout_rows !== -1;

export class DesktopCube {
    constructor() {
        // Off until kairod says otherwise.
        this._settings = {enabled: false, duration: 700, overview: true, drag: true};
        this._patches = [];
        this._dragGesture = null;
    }

    destroy() {
        this._unpatch();
        this._setDrag(false);
    }

    /** kairod's DesktopCube property: [on, duration in ms, overview, drag]. */
    apply([enabled, duration, overview, drag]) {
        this._settings = {enabled, duration, overview, drag};
        this._unpatch();
        if (enabled) {
            this._patchSwitch();
            if (overview)
                this._patchOverview();
        }
        this._setDrag(enabled && drag);
    }

    _patch(object, name, make) {
        const own = Object.getOwnPropertyDescriptor(object, name);
        const replacement = make(own);
        Object.defineProperty(object, name, {configurable: true, ...replacement});
        this._patches.push(() => {
            if (own)
                Object.defineProperty(object, name, own);
            else
                delete object[name];
        });
    }

    _unpatch() {
        const patched = this._patches.length > 0;
        this._patches.reverse().forEach(undo => undo());
        this._patches = [];
        // The overview may be open: back to GNOME's layout.
        if (patched) {
            for (const view of this._overviewViews()) {
                view._workspaces?.forEach(w => {
                    w.disconnectObject(this);
                    setSide(w, null);
                    w.opacity = 255;
                });
                view._updateWorkspacesState?.();
                view.queue_relayout();
            }
        }
    }

    _overviewViews() {
        const views = Main.overview._overview?.controls?._workspacesDisplay?._workspacesViews ?? [];
        // A second monitor's view sits inside another actor.
        return views.map(v => v._workspacesView ?? v);
    }

    // The animation of a switch, by shortcut or by swipe: `progress` says
    // where between the workspaces it is.
    _patchSwitch() {
        const settings = this._settings;
        this._patch(MonitorGroup.prototype, 'progress', own => ({
            get: own.get,
            set(progress) {
                own.set.call(this, progress);
                if (!horizontal())
                    return;
                const {width, height} = this._monitor;
                const part = Math.abs(progress - Math.round(progress));
                const back = BACK * Math.sin(Math.PI * part);
                for (const group of this._workspaceGroups) {
                    const at = this._getWorkspaceGroupProgress(group) - progress;
                    const rtl = this.get_text_direction() === Clutter.TextDirection.RTL;
                    const matrix = prismSide(width, height, (rtl ? -at : at) * 90 * DEGREES, {
                        step: 90 * DEGREES, back,
                        // GNOME has them in a row; each goes back to the middle.
                        shift: -(group.x + this._container.x),
                    });
                    group.visible = matrix !== null;
                    if (matrix)
                        group.set_transform(matrix);
                }
                this.queue_redraw();
            },
        }));
        // GNOME's quarter of a second is too quick to see a cube turn.
        this._patch(MonitorGroup.prototype, 'ease_property', () => ({
            value(name, target, params) {
                if (name === 'progress') {
                    const whole = Math.min(1, Math.abs(target - this.progress));
                    params = {...params, duration: Math.max(params.duration, settings.duration * whole)};
                    // A swipe is already moving; a shortcut starts from rest.
                    if (whole === 1)
                        params.mode = Clutter.AnimationMode.EASE_IN_OUT_CUBIC;
                }
                return Clutter.Actor.prototype.ease_property.call(this, name, target, params);
            },
        }));
    }

    _patchOverview() {
        // Side by side, every workspace goes in the same place in the
        // middle; turning them does the rest.
        this._patch(WorkspacesView.prototype, '_getSpacing', own => ({
            value(box, fitMode, vertical) {
                if (fitMode !== SINGLE || vertical)
                    return own.value.call(this, box, fitMode, vertical);
                const [, width] = this._workspaces[0].get_preferred_width(box.get_height());
                return -width;
            },
        }));
        const cube = this;
        this._patch(WorkspacesView.prototype, '_updateWorkspacesState', own => ({
            value() {
                own.value.call(this);
                if (!horizontal())
                    return;
                const turn = (workspace, i) => cube._turn(this, workspace, i);
                this._workspaces.forEach((workspace, i) => {
                    // Its size changes after this, while the overview opens.
                    workspace.disconnectObject(cube);
                    workspace.connectObject('notify::allocation', () => turn(workspace, i), cube);
                    turn(workspace, i);
                });
            },
        }));
        for (const view of this._overviewViews()) {
            view._updateWorkspacesState?.();
            view.queue_relayout();
        }
    }

    // Puts the overview's workspace `i` on its side of the cube.
    _turn(view, workspace, i) {
        if (!workspace.has_allocation())
            return;
        // Unfolds into the row above the app grid.
        const folded = 1 - view._fitModeAdjustment.value;
        const current = view._scrollAdjustment.value;
        const rtl = view.text_direction === Clutter.TextDirection.RTL;
        const angle = (rtl ? current - i : i - current) * OVERVIEW_ANGLE * folded;
        const matrix = prismSide(...workspace.allocation.get_size(), angle, {step: OVERVIEW_ANGLE, apart: OVERVIEW_APART});
        setSide(workspace, folded ? matrix : null);
        workspace.opacity = matrix ? 255 : 0;
    }

    // Dragging the top bar sideways, as if it were a swipe. With a maximized
    // window under it, GNOME uses that drag to pull the window down.
    _setDrag(on) {
        if (on === Boolean(this._dragGesture))
            return;
        if (!on) {
            this._bindings.forEach(b => b.unbind());
            Main.panel.remove_action(this._dragGesture);
            this._dragGesture = null;
            return;
        }
        const tracker = Main.wm._workspaceAnimation?._swipeTracker;
        if (!tracker?._touchGesture)
            return;
        const gesture = new tracker._touchGesture.constructor(
            Shell.ActionMode.NORMAL, 1, Clutter.GestureTriggerEdge.AFTER);
        gesture.connect('begin', (...args) => tracker._beginGesture(...args));
        gesture.connect('update', (...args) => tracker._updateGesture(...args));
        gesture.connect('end', (...args) => tracker._endTouchGesture(...args));
        gesture.connect('cancel', (...args) => tracker._cancelTouchGesture(...args));
        this._bindings = ['enabled', 'orientation', 'distance'].map(name =>
            tracker.bind_property(name, gesture, name, GObject.BindingFlags.SYNC_CREATE));
        Main.panel.add_action_full('kairo-cube', Clutter.EventPhase.CAPTURE, gesture);
        this._dragGesture = gesture;
    }
}
