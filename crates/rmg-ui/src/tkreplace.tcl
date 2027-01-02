# SPDX-License-Identifier: MIT
# rMagic: the device parameter dialog of Magic's toolkit (tcltk/toolkit.tcl) without Tk.
#
# toolkit.tcl builds a Tk window ".params" whose fields keep their values in the variables
# magic::<param>_val (here fully qualified, ::magic::<param>_val: Tcl 9 no longer resolves the
# relative name from inside namespace ::magic to the global one, as Tcl 8 did). Here the same procedures record the form instead (::rmg::gc) and
# rMagic's UI shows it as a native window; everything else in toolkit.tcl (defaults,
# checks, dependencies, create / change, hashing, drawing) runs unchanged. The few Tk widget
# commands toolkit uses outside the dialog (.params.title.ient get / insert / delete,
# .params.title.glab configure, .params.buttons.apply|okay config -command, wm state /
# raise / destroy .params) are small stand-ins defined only when Tk is absent.

namespace eval ::rmg {
    variable gc
    array set gc {open 0 gen 0 raise 0 title {} type {} library {} gname {} inst {}
                  fields {} deps {} apply {} okay {} reset {} close {}}
}

proc ::rmg::gc_touch {} { incr ::rmg::gc(gen) }

# ---- stand-ins for the Tk widgets toolkit.tcl touches outside the dialog -----------------

if {[info commands toplevel] eq {}} {
    proc .params.title.ient {op args} {
        switch -- $op {
            get    { return $::rmg::gc(inst) }
            delete { set ::rmg::gc(inst) {} }
            insert { set ::rmg::gc(inst) [lindex $args end] }
        }
        ::rmg::gc_touch
        return {}
    }
    proc .params.title.glab {op args} {
        if {[lindex $args 0] eq "-text"} { set ::rmg::gc(gname) [lindex $args 1]; ::rmg::gc_touch }
        return {}
    }
    foreach b {apply okay} {
        proc .params.buttons.$b {op args} [string map [list %B $b] {
            if {[lindex $args 0] eq "-command"} { set ::rmg::gc(%B) [lindex $args 1]; ::rmg::gc_touch }
            return {}
        }]
    }
    # the native windows standing in for Tk toplevels: open state per path
    namespace eval ::rmg { variable win; array set win {} }
    proc ::rmg::win_open {path} {
        if {$path eq ".params"} { return $::rmg::gc(open) }
        return [expr {[info exists ::rmg::win($path)] && $::rmg::win($path)}]
    }
    proc ::rmg::win_set {path on} {
        if {$path eq ".params"} { set ::rmg::gc(open) $on; ::rmg::gc_touch; return }
        set ::rmg::win($path) $on
        incr ::rmg::wingen
    }
    set ::rmg::wingen 0
    if {[info commands wm] eq {}} {
        proc wm {op win args} {
            if {![::rmg::win_open $win]} { error "bad window path name \"$win\"" }
            if {$op eq "state"} { return normal }
            return {}
        }
    }
    if {[info commands raise] eq {}} {
        proc raise {win args} {
            if {$win eq ".params"} { set ::rmg::gc(raise) 1; ::rmg::gc_touch }
        }
    }
    if {[info commands destroy] eq {}} {
        proc destroy {args} { foreach w $args { ::rmg::win_set $w 0 } }
    }
}

# ---- the dialog: toolkit's own gencell_dialog up to its Tk part, then the form ------------

if {[info commands magic::gencell_dialog] ne {} && [info commands toplevel] eq {}} {
    set body [info body magic::gencell_dialog]
    set cut [string first "   # Destroy children, not the top-level window" $body]
    if {$cut > 0} {
        set head [string range $body 0 [expr {$cut - 1}]]
        proc magic::gencell_dialog {instname gencell_type library parameters} $head[string map {} {
   # rMagic: the form instead of Tk widgets
   set ::rmg::gc(title) $ttext
   set ::rmg::gc(type) $gencell_type
   set ::rmg::gc(library) $library
   set ::rmg::gc(gname) $gname
   set ::rmg::gc(inst) $itext
   set ::rmg::gc(fields) {}
   set ::rmg::gc(deps) {}
   if {$instname == {}} {
      set ::rmg::gc(apply) "set inst \[magic::gencell_create $gencell_type $library {}\] ; magic::gencell_dialog \$inst $gencell_type $library {}"
      set ::rmg::gc(okay) "$::rmg::gc(apply) ; destroy .params"
      set ::rmg::gc(applylabel) Create
      set ::rmg::gc(okaylabel) {Create and Close}
   } else {
      set instname [string map {\[ \\\[ \] \\\]} $instname]
      set ::rmg::gc(apply) "magic::gencell_change $instname $gencell_type $library {}"
      set ::rmg::gc(okay) "$::rmg::gc(apply) ; destroy .params"
      set ::rmg::gc(applylabel) Apply
      set ::rmg::gc(okaylabel) Okay
   }
   set ::rmg::gc(reset) "magic::gencell_dialog {} ${gencell_type} ${library} {}"
   set ::rmg::gc(close) "destroy .params"
   set ::rmg::gc(open) 1
   ${library}::${gencell_type}_dialog $parameters
   magic::add_check_callbacks $gencell_type $library
   set ::rmg::gc(raise) 1
   ::rmg::gc_touch
}]
    }
    unset body cut
}

# ---- field builders: record kind, name, label and choices; values in magic::<p>_val -------

proc ::rmg::gc_value {pname parameters dflt} {
    if {[dict exists $parameters $pname]} { return [dict get $parameters $pname] }
    return $dflt
}

proc magic::add_entry {pname ptext parameters} {
    set ::magic::${pname}_val [::rmg::gc_value $pname $parameters ""]
    lappend ::rmg::gc(fields) [list entry $pname $ptext {}]
}

proc magic::add_checkbox {pname ptext parameters} {
    set ::magic::${pname}_val [::rmg::gc_value $pname $parameters ""]
    lappend ::rmg::gc(fields) [list check $pname $ptext {}]
}

proc magic::add_message {pname ptext parameters {color blue}} {
    set ::magic::${pname}_val [::rmg::gc_value $pname $parameters ""]
    lappend ::rmg::gc(fields) [list message $pname $ptext $color]
}

proc magic::add_selectlist {pname ptext all_values parameters {itext ""}} {
    set ::magic::${pname}_val [::rmg::gc_value $pname $parameters $itext]
    lappend ::rmg::gc(fields) [list select $pname $ptext $all_values]
}

proc magic::add_selectindex {pname ptext all_values parameters {ival 0}} {
    set ::magic::${pname}_val [::rmg::gc_value $pname $parameters $ival]
    lappend ::rmg::gc(fields) [list index $pname $ptext $all_values]
}

# the values of the editable fields (entries, checkboxes, choices), as the Tk version
proc magic::gencell_getparams {} {
    set parameters [dict create]
    foreach f $::rmg::gc(fields) {
        lassign $f kind pname
        if {$kind in {entry check select index}} {
            dict set parameters $pname [set ::magic::${pname}_val]
        }
    }
    return $parameters
}

proc magic::gencell_setparams {parameters} {
    if {!$::rmg::gc(open)} return
    foreach f $::rmg::gc(fields) {
        lassign $f kind pname
        if {$pname eq "gencell"} continue
        if {[dict exists $parameters $pname]} {
            set ::magic::${pname}_val [dict get $parameters $pname]
        }
    }
    ::rmg::gc_touch
}

# dependencies: what a field's change runs (Return / FocusOut / menu pick in Tk)
proc magic::add_dependency {callback gencell_type library args} {
    if {[llength $args] == 0} {
        set parameters [${library}::${gencell_type}_defaults]
        magic::add_dependency $callback $gencell_type $library {*}[dict keys $parameters]
        return
    }
    foreach pname $args {
        dict lappend ::rmg::gc(deps) $pname \
            "magic::update_dialog [list $callback] $pname $gencell_type $library"
    }
}

proc magic::add_check_callbacks {gencell_type library} {
    foreach f $::rmg::gc(fields) {
        lassign $f kind pname
        if {$kind in {entry check select index}} {
            magic::add_dependency {} $gencell_type $library $pname
        }
    }
}

# ---- for the UI ---------------------------------------------------------------------------

# the form, one item per line, fields separated by tabs (choices joined by \x1f)
proc ::rmg::gc_state {} {
    set out [list "open\t$::rmg::gc(open)" "gen\t$::rmg::gc(gen)" "title\t$::rmg::gc(title)" \
        "type\t$::rmg::gc(type)" "library\t$::rmg::gc(library)" "gname\t$::rmg::gc(gname)" \
        "inst\t$::rmg::gc(inst)"]
    foreach k {applylabel okaylabel} {
        if {[info exists ::rmg::gc($k)]} { lappend out "$k\t$::rmg::gc($k)" }
    }
    foreach f $::rmg::gc(fields) {
        lassign $f kind pname ptext extra
        set v [expr {[info exists ::magic::${pname}_val] ? [set ::magic::${pname}_val] : ""}]
        lappend out [join [list field $kind $pname $ptext $v [join $extra \x1f]] \t]
    }
    return [join $out \n]
}

# a field changed in the UI: set its variable and run its dependencies
proc ::rmg::gc_set {pname value} {
    set ::magic::${pname}_val $value
    if {[dict exists $::rmg::gc(deps) $pname]} {
        foreach cmd [dict get $::rmg::gc(deps) $pname] { uplevel #0 $cmd }
    }
    ::rmg::gc_touch
}

# a button: apply / okay / reset / close
proc ::rmg::gc_button {which} {
    uplevel #0 $::rmg::gc($which)
    ::rmg::gc_touch
}

# ---- menus added by scripts and PDKs (bsitools.tcl, toolkit.tcl): recorded for the UI -----
# The Tk versions pack a menubutton into the wrapper's title bar; here each menu is recorded
# (title, items) and rMagic shows it after Magic's menus (the macOS menu bar or the window's).

namespace eval ::rmg {
    variable um
    array set um {gen 0 order {}}
}

proc ::rmg::um_menu {key title} {
    if {$key ni $::rmg::um(order)} {
        lappend ::rmg::um(order) $key
        set ::rmg::um(items,$key) {}
    }
    set ::rmg::um(title,$key) $title
    incr ::rmg::um(gen)
}
proc ::rmg::um_item {key kind label cmd} {
    if {$key ni $::rmg::um(order)} { ::rmg::um_menu $key $key }
    lappend ::rmg::um(items,$key) [list $kind $label $cmd]
    incr ::rmg::um(gen)
}

# the menus, one line per item: menu title, kind (command / separator), label, command
proc ::rmg::um_state {} {
    set out {}
    foreach key $::rmg::um(order) {
        foreach it $::rmg::um(items,$key) {
            lassign $it kind label cmd
            lappend out [join [list $::rmg::um(title,$key) $kind $label $cmd] \t]
        }
    }
    return [join $out \n]
}

if {[info commands toplevel] eq {}} {
    # bsitools.tcl
    proc magic::add_menu {framename toolname button_text} { ::rmg::um_menu $toolname $button_text }
    proc magic::add_menu_command {framename toolname button_text command} {
        ::rmg::um_item $toolname command $button_text $command
    }
    proc magic::add_menu_separator {framename toolname} { ::rmg::um_item $toolname separator {} {} }
    # toolkit.tcl
    proc magic::add_toolkit_menu {framename button_text {library toolkit}} {
        ::rmg::um_menu $library $button_text
    }
    proc magic::add_toolkit_button {framename button_text gencell_type {library toolkit} args} {
        ::rmg::um_item $library command $button_text "magic::gencell ${library}::$gencell_type {} $args"
    }
    proc magic::add_toolkit_command {framename button_text command {library toolkit} args} {
        ::rmg::um_item $library command $button_text "$command $args"
    }
    proc magic::add_toolkit_separator {framename {library toolkit}} {
        ::rmg::um_item $library separator {} {}
    }
}


# ---- PDK start-up (P6-2) ------------------------------------------------------------------
# A PDK's device script (e.g. IHP's ihp-sg13g2.tcl, sourced by its .magicrc) adds its menus
# from Opts(callback), which Magic's Tk wrapper runs with $framename when it opens a layout
# window; the callback also adds items to the window's Tk menus
# (${layoutframe}.titlebar.mbuttons.<menu>.toolmenu add / insert). Here those menu widgets
# are stand-ins that add the items to rMagic's own menus (::rmg::um key "tk:<title>"; an
# inserted item's kind carries its Tk index: "command@4").

# Tk menu button name -> menu title (wrapper.tcl)
array set ::rmg::tkmenu_title {file File edit Edit cell Cell win Window layers Layers
    drc Drc opts Options}

proc ::rmg::tkmenu {m op args} {
    set title $::rmg::tkmenu_title($m)
    switch -- $op {
        add { set at end; set kind [lindex $args 0]; set opts [lrange $args 1 end] }
        insert { lassign $args at kind; set opts [lrange $args 2 end] }
        cget - entryconfigure - configure - delete - index { return {} }
        default { error "rMagic: menu $op is not supported" }
    }
    set label {}; set cmd {}
    foreach {o v} $opts {
        switch -- $o { -label { set label $v } -command { set cmd $v } }
    }
    # checkbuttons / cascades in a PDK's additions are shown as plain commands
    if {$kind ne "separator"} { set kind command }
    if {$at ne "end"} { append kind @$at }
    ::rmg::um_menu "tk:$title" $title
    ::rmg::um_item "tk:$title" $kind $label $cmd
    return {}
}

# run once, after start-up (the .magicrc has loaded the PDK by then)
proc ::rmg::pdk_init {} {
    if {[info exists ::rmg::pdk_done] || ![info exists ::Opts(callback)]
        || [string trim $::Opts(callback)] eq {}} return
    set ::rmg::pdk_done 1
    set framename .rmg
    foreach m [array names ::rmg::tkmenu_title] {
        foreach f [list $framename $framename.pane.top] {
            proc ::$f.titlebar.mbuttons.$m.toolmenu {args} "::rmg::tkmenu $m {*}\$args"
        }
    }
    if {[catch {eval $::Opts(callback)} e]} {
        puts stderr "rMagic: PDK menu set-up (Opts(callback)): $e"
    }
}

# wrapper.tcl's command entry under the layout (a PDK's Opts(cmdentry) 1): rMagic's
# console is the command entry
if {[info commands addcommandentry] eq {}} {
    proc addcommandentry {framename} {
        puts "rMagic: the command entry is the console (Cmd+K)"
    }
}

# A script's file dialog (tk_getOpenFile / tk_getSaveFile; IHP's sg13g2::importspice).
# Tk's dialog blocks until the user answers; the Magic thread cannot wait for the UI, so
# the first call records a request (kind, the procedure that asked = [info level 1],
# title) and returns "" (the scripts then do nothing); the app shows its file dialog,
# and ::rmg::file_answer runs that procedure again with the file as the answer.
set ::rmg::filereq {}
if {[info commands toplevel] eq {}} {
    foreach {cmd kind} {tk_getOpenFile open tk_getSaveFile save} {
        proc ::$cmd {args} [string map [list KIND $kind] {
            if {[info exists ::rmg::file_ans]} {
                set f $::rmg::file_ans
                unset ::rmg::file_ans
                return $f
            }
            if {[info level] > 1} {
                set title {}
                if {[dict exists $args -title]} { set title [dict get $args -title] }
                set ::rmg::filereq [list KIND [info level 1] $title]
            }
            return {}
        }]
    }
}
proc ::rmg::take_filereq {} {
    set r $::rmg::filereq
    set ::rmg::filereq {}
    if {$r ne {}} { set ::rmg::file_cmd [lindex $r 1] }
    return $r
}
proc ::rmg::file_answer {path} {
    set ::rmg::file_ans $path
    set cmd $::rmg::file_cmd
    try {
        uplevel #0 $cmd
    } finally {
        unset -nocomplain ::rmg::file_ans
    }
}

# ---- Escape in the layout ---------------------------------------------------------------------
# Ends what the current tool is doing (a wire, a move or copy with the pick tool) and goes
# back to the box tool. tools.tcl's own cancel only clears the selection: shapes that the
# pick tool took out of the layout would be lost, so they are put back with undo.

namespace eval ::rmg {
    variable pick_mark {}  ;# undo list before the pick tool picked something up
}

# before magic::startselect: the start of a pick, not the drop that ends it or a copy
proc ::rmg::pick_started {call op} {
    if {$::Opts(motion) ne {}} return
    set ::rmg::pick_mark {}
    if {[lindex $call 2] eq "pick"} { set ::rmg::pick_mark [::rmg::undo_mark] }
}
if {[info commands ::magic::startselect] ne {}} {
    trace add execution ::magic::startselect enter ::rmg::pick_started
}

proc ::rmg::escape {win} {
    if {[info exists ::Opts(motion)] && $::Opts(motion) ne {}} {
        # the window it started in, which may be another than the one with the pointer
        set w [lindex [::rmg::motion_windows] 0]
        if {$w ne {}} { set win $w }
        if {$::Opts(tool) eq "wiring"} {
            magic::trackwire $win cancel
        } else {
            set mark $::rmg::pick_mark
            set ::rmg::pick_mark {}
            if {$mark ne {}} {
                while {[::rmg::undo_after $mark]} { undo }
            }
            magic::cancelselect $win
        }
    }
    if {[info exists ::Opts(tool)] && $::Opts(tool) ne "box"} { magic::tool box }
    return {}
}

# ---- key bindings (Options ▸ Key Bindings, keybind.rs) --------------------------------------
# Magic's key bindings are its macros, one set per tool (tools.tcl: box, wiring, nettool,
# pick). `macro KEY CMD` defines in the current tool's set, so a binding of another tool is
# set by switching to it and back. The defaults are Magic's start-up bindings and rMagic's
# keys for menu options (keybindings_default.tcl), taken by ::rmg::kb_snapshot before the
# user's file; that file (~/.rmagic/keybindings.tcl) holds the differences as
# ::rmg::kb_set lines.

namespace eval ::rmg {
    variable kb_default; array set kb_default {}
    variable kb_menu_keys {}
    variable menureq {}
}

# run a menu option by its path ("File > Open..."): the window does it in its next frame
proc ::rmg::menu {path} { lappend ::rmg::menureq $path; return {} }
proc ::rmg::take_menureq {} {
    set r $::rmg::menureq
    set ::rmg::menureq {}
    return [join $r \x1f]
}

proc ::rmg::kb_tools {} {
    set out {}
    foreach t {box wiring nettool pick} {
        if {![catch {macro $t list} l] && [llength $l] > 0} { lappend out $t }
    }
    return $out
}

# run a script in each of the tools (variable t), then go back to the current one
proc ::rmg::kb_each {tools script} {
    set cur box
    if {[info exists ::Opts(tool)]} { set cur $::Opts(tool) }
    set now $cur
    upvar 1 t t
    set r [catch {
        foreach t $tools {
            if {$t ne $now} { magic::tool $t; set now $t }
            uplevel 1 $script
        }
    } e]
    if {$now ne $cur} { magic::tool $cur }
    if {$r} { error $e }
}

# the tool's bindings: key, command, 1 if interactive (imacro); one per line, tab-separated
proc ::rmg::kb_list {tool} {
    set inter {}
    catch {foreach {k v} [imacro $tool list] { dict set inter $k 1 }}
    set out {}
    foreach {k v} [macro $tool list] {
        lappend out [join [list $k [string map {\t { } \n { }} $v] [dict exists $inter $k]] \t]
    }
    return [join $out \n]
}

proc ::rmg::kb_menu_key {key path} { lappend ::rmg::kb_menu_keys $key $path }

# rMagic's keys for menu options, where the key is free
proc ::rmg::kb_defaults {} {
    # Escape, in every tool
    if {[::rmg::kb_tools] eq {}} {
        if {![dict exists [macro list] ^\[]} { macro ^\[ {::rmg::escape %W} }
        return
    }
    ::rmg::kb_each [::rmg::kb_tools] {
        # tools.tcl removes these with an empty macro, which ends `macro list` early
        if {$t eq "nettool"} {
            foreach b {Shift_Button1 Shift_Button2 Shift_Button3} { macro $b "#" }
        }
        set have [macro $t list]
        if {![dict exists $have ^\[]} { macro ^\[ {::rmg::escape %W} }
        foreach {k path} $::rmg::kb_menu_keys {
            if {![dict exists $have $k]} { macro $k [list ::rmg::menu $path] }
        }
    }
}

proc ::rmg::kb_snapshot {} {
    foreach t [::rmg::kb_tools] { set ::rmg::kb_default($t) [::rmg::kb_list $t] }
}

# set (or with an empty command, remove) a binding of `tool` ("all": of every tool). A
# removed binding becomes "#" (a Tcl comment: does nothing): Magic's `macro KEY ""` deletes
# the macro but leaves an empty slot that makes `macro list` stop there, hiding every
# binding after it.
proc ::rmg::kb_set {tool key cmd {interactive 0}} {
    set tools [::rmg::kb_tools]
    if {$tool ne "all"} {
        if {$tool ni $tools} { error "\"$tool\" is not a tool (all, [join $tools {, }])" }
        set tools [list $tool]
    }
    if {[info exists ::rmg::kb_seen]} {
        foreach t $tools {
            if {[dict exists $::rmg::kb_seen $t,$key]} {
                set ::rmg::kb_twice "$key is set more than once (this line wins)"
            }
            dict set ::rmg::kb_seen $t,$key 1
        }
    }
    if {$cmd eq {}} { set cmd "#"; set interactive 0 }
    set verb [expr {$interactive ? "imacro" : "macro"}]
    ::rmg::kb_each $tools {
        $verb $key $cmd
        # Magic ignores a key name it does not know (it only prints a message); the name it
        # lists may differ from the one given (XK_a / a), so look for the command
        if {$cmd ni [dict values [macro $t list]]} {
            error "\"$key\" is not a key name Magic knows (examples: a, XK_F5, Control_XK_s, Shift_Button1)"
        }
    }
    return {}
}

# the differences from the defaults, as ::rmg::kb_set lines (the user's file); one line
# with the tool "all" for a change made in every tool
proc ::rmg::kb_changes {} {
    set tools [::rmg::kb_tools]
    set changes {}
    foreach t $tools {
        set cur {}
        foreach l [split [::rmg::kb_list $t] \n] {
            lassign [split $l \t] k v i
            dict set cur $k [list $v $i]
        }
        set def {}
        if {[info exists ::rmg::kb_default($t)]} {
            foreach l [split $::rmg::kb_default($t) \n] {
                lassign [split $l \t] k v i
                dict set def $k [list $v $i]
            }
        }
        dict for {k vi} $cur {
            # a removed binding of a key that had none by default: as if never set
            if {![dict exists $def $k] && [lindex $vi 0] eq "#"} continue
            if {![dict exists $def $k] || [dict get $def $k] ne $vi} {
                dict lappend changes [list $k {*}$vi] $t
            }
        }
        dict for {k vi} $def {
            if {![dict exists $cur $k]} { dict lappend changes [list $k {}] $t }
        }
    }
    set out {}
    dict for {kvi in} $changes {
        if {[llength $tools] > 1 && [llength $in] == [llength $tools]} { set in all }
        foreach t $in { lappend out [list ::rmg::kb_set $t {*}$kvi] }
    }
    return [join $out \n]
}

# one key of a tool ("all": of every tool) back to its default
proc ::rmg::kb_restore {tool key} {
    foreach t [expr {$tool eq "all" ? [::rmg::kb_tools] : $tool}] {
        set v {}; set i 0
        if {[info exists ::rmg::kb_default($t)]} {
            foreach dl [split $::rmg::kb_default($t) \n] {
                lassign [split $dl \t] dk dv di
                if {$dk eq $key} { set v $dv; set i $di }
            }
        }
        ::rmg::kb_set $t $key $v $i
    }
}

# back to the defaults: one tool, or all
proc ::rmg::kb_reset {{tool {}}} {
    foreach l [split [::rmg::kb_changes] \n] {
        if {$l eq {}} continue
        lassign $l - t k
        if {$tool eq {}} {
            ::rmg::kb_restore $t $k
        } elseif {$t in [list all $tool]} {
            ::rmg::kb_restore $tool $k
        }
    }
}

# run a bindings file, each command on its own: an error is reported with its line, and the
# rest still runs. Returns the messages, one per line.
proc ::rmg::kb_load {path} {
    set f [open $path r]
    try { chan configure $f -encoding utf-8; set text [read $f] } finally { close $f }
    set out {}; set acc {}; set n 0; set start 1
    set ::rmg::kb_seen {}
    foreach l [split $text \n] {
        incr n
        if {$acc eq {}} {
            if {[string trim $l] eq {} || [string index [string trimleft $l] 0] eq "#"} continue
            set start $n
        }
        append acc $l \n
        if {![info complete $acc]} continue
        set cmd $acc; set acc {}
        unset -nocomplain ::rmg::kb_twice
        if {[catch {uplevel #0 $cmd} e]} { lappend out "line $start: [string map {\n { }} $e]" }
        if {[info exists ::rmg::kb_twice]} { lappend out "line $start: $::rmg::kb_twice" }
    }
    if {$acc ne {}} { lappend out "line $start: a brace, bracket or quote is not closed" }
    unset ::rmg::kb_seen
    return [join $out \n]
}

# write every key in effect to a file, to change and load again
proc ::rmg::kb_export {path} {
    set tools [::rmg::kb_tools]
    set where {}
    foreach t $tools {
        foreach l [split [::rmg::kb_list $t] \n] {
            lassign [split $l \t] k v i
            if {$v eq "#"} { set v {}; set i 0 }
            dict lappend where [list $k $v $i] $t
        }
    }
    foreach g [list menu all {*}$tools] { set lines($g) {} }
    dict for {kvi in} $where {
        lassign $kvi k v i
        if {!$i} { set kvi [list $k $v] }
        if {[llength $in] == [llength $tools]} {
            set g [expr {[string match "::rmg::menu *" $v] ? "menu" : "all"}]
            lappend lines($g) [list ::rmg::kb_set all {*}$kvi]
        } else {
            foreach t $in { lappend lines($t) [list ::rmg::kb_set $t {*}$kvi] }
        }
    }
    set f [open $path w]
    try {
        chan configure $f -encoding utf-8
        puts $f "# rMagic key bindings: every key when this file was saved. Change it, then load it"
        puts $f "# with Options > Key Bindings > Load file, or in the console: keybindings load FILE"
        puts $f "#"
        puts $f "#   ::rmg::kb_set TOOL KEY COMMAND ?1?"
        puts $f "#"
        puts $f "# TOOL is all, [join $tools {, }]. With 1, the command goes to the command line to be"
        puts $f "# completed. Loading starts from the default keys, so to remove a key give it an"
        puts $f "# empty command, {}; deleting its line leaves the default."
        foreach {g title} {menu "Menu options" all "Magic commands, in every tool"} {
            puts $f "\n# $title"
            # by menu, or by key
            set by [expr {$g eq "menu" ? 3 : 2}]
            foreach l [lsort -dictionary -index $by $lines($g)] { puts $f $l }
        }
        foreach t $tools {
            if {$lines($t) eq {}} continue
            puts $f "\n# Only in the $t tool"
            foreach l [lsort -dictionary -index 2 $lines($t)] { puts $f $l }
        }
    } finally { close $f }
}

# `history` for the console's own list: the window lists or saves it in its next frame.
# Tcl's other history commands stay (Tcl loads its command only at the first use)
if {[info commands ::rmg::tcl_history] eq {}} {
    catch {auto_load history}
    if {[info commands ::history] eq {}} { proc ::history {args} {} }
    rename ::history ::rmg::tcl_history
}
proc ::history {args} {
    set rest [lassign $args op]
    if {$op eq {}} { return [::rmg::menu "history list"] }
    if {$op ne "save"} { return [uplevel 1 [list ::rmg::tcl_history {*}$args]] }
    set usage "usage: history save ?-commands? ?-force? FILE"
    set commands 0
    set force 0
    set path {}
    foreach a $rest {
        if {$a eq "-commands"} {
            set commands 1
        } elseif {$a eq "-force"} {
            set force 1
        } elseif {$path eq {} && ![string match -* $a]} {
            set path $a
        } else {
            error $usage
        }
    }
    if {$path eq {}} { error $usage }
    if {![catch {file tildeexpand $path} p]} { set path $p }
    return [::rmg::menu "history save $commands $force [file normalize $path]"]
}

# the console's command for key bindings files
proc ::keybindings {{op help} {path {}}} {
    set usage "keybindings load FILE   use the keys in FILE, now and after a restart\n\
               keybindings save FILE   write every key to FILE, to change and load\n\
               keybindings reset       the default keys"
    if {$path ne {}} {
        if {![catch {file tildeexpand $path} p]} { set path $p }
        set path [file normalize $path]
    }
    switch -- $op {
        load {
            if {$path eq {}} { error "usage: keybindings load FILE" }
            close [open $path r] ;# before the keys change
            ::rmg::kb_reset
            set bad [::rmg::kb_load $path]
            # the window keeps the file for the next start (keybind.rs, loaded)
            set ::rmg::kb_loaded [list $path $bad]
            ::rmg::menu "keybindings loaded"
            if {$bad ne {}} { return "loaded $path, with problems:\n$bad" }
            return "loaded $path"
        }
        save {
            if {$path eq {}} { error "usage: keybindings save FILE" }
            ::rmg::kb_export $path
            return "saved $path"
        }
        reset {
            ::rmg::kb_reset
            ::rmg::menu "keybindings changed"
            return "the default keys are in effect"
        }
        help { return $usage }
        default { error $usage }
    }
}

# ---- the maze router helper (mazeroute.tcl) ----------------------------------------------
# Its procedures drive two listboxes and a label of the Tk window .mazehelper; here those
# widget commands are stand-ins keeping the lists, and rMagic shows them in a native window.

namespace eval ::rmg { variable lb; array set lb {} }

# a listbox stand-in: items and selected indices
proc ::rmg::listbox {path op args} {
    upvar #0 ::rmg::lb($path,items) items ::rmg::lb($path,sel) sel
    if {![info exists items]} { set items {}; set sel {} }
    set idx {{i} {
        upvar 1 items items
        if {$i eq "end"} { return [expr {[llength $items] - 1}] }
        return $i
    }}
    switch -- $op {
        insert {
            set at [lindex $args 0]
            set at [expr {$at eq "end" ? [llength $items] : $at}]
            set items [linsert $items $at {*}[lrange $args 1 end]]
        }
        delete {
            set a [apply $idx [lindex $args 0]]
            set b [expr {[llength $args] > 1 ? [apply $idx [lindex $args 1]] : $a}]
            set items [lreplace $items $a $b]
            set sel {}
        }
        get {
            set a [apply $idx [lindex $args 0]]
            if {[llength $args] > 1} { return [lrange $items $a [apply $idx [lindex $args 1]]] }
            return [lindex $items $a]
        }
        size { return [llength $items] }
        curselection { return [lsort -integer $sel] }
        select - selection {
            set sub [lindex $args 0]
            set a [apply $idx [lindex $args 1]]
            set b [expr {[llength $args] > 2 ? [apply $idx [lindex $args 2]] : $a}]
            # indices outside the list are ignored, as Tk clamps them
            set n [llength $items]
            for {set i [expr {max($a, 0)}]} {$i <= min($b, $n - 1)} {incr i} {
                if {$sub eq "set" && $i ni $sel} { lappend sel $i }
                if {$sub eq "clear"} { set sel [lsearch -all -inline -not -exact $sel $i] }
            }
            set sel [lmap i $sel {expr {$i < $n ? $i : [continue]}}]
        }
    }
    incr ::rmg::wingen
    return {}
}

if {[info commands toplevel] eq {} && [info commands genmazehelper] ne {}} {
    foreach col {unrouted routed} {
        proc .mazehelper.$col.contents {op args} "::rmg::listbox .mazehelper.$col.contents \$op {*}\$args"
    }
    set ::rmg::lb(netlist) "(no netlist loaded)"
    proc .mazehelper.mazemenu.netlist {op args} {
        if {$op eq "cget"} { return $::rmg::lb(netlist) }
        if {[lindex $args 0] eq "-text"} { set ::rmg::lb(netlist) [lindex $args 1]; incr ::rmg::wingen }
        return {}
    }
    if {[info commands tk_getOpenFile] eq {}} {
        proc tk_getOpenFile {args} { return {} }   ;# the native window passes the file
    }
    proc genmazehelper {} {
        global Opts
        set Opts(preproutes) 0
        set Opts(fenced) 0
        ::rmg::win_set .mazehelper 1
    }
    # the router's layer and contact parameters (the Tk version is unfinished upstream)
    proc genmazeparams {} { ::rmg::win_set .mazeparams 1 }
    ::rmg::um_menu rmgtools Tools
    ::rmg::um_item rmgtools command {Maze Router...} genmazehelper
}

# techbuilder.tcl (an unfinished BLT prototype, sourced by nothing): a native window
proc ::rmg::techbuilder {} { ::rmg::win_set .techbuilder 1 }
if {[info commands toplevel] eq {}} {
    ::rmg::um_menu rmgtools Tools
    ::rmg::um_item rmgtools command {Technology Builder...} ::rmg::techbuilder
}

# the maze helper's state for the UI: netlist label, then the two lists with selections
proc ::rmg::maze_state {} {
    set out [list "open\t[::rmg::win_open .mazehelper]" "params\t[::rmg::win_open .mazeparams]" \
        "netlist\t$::rmg::lb(netlist)"]
    foreach col {unrouted routed} {
        set p .mazehelper.$col.contents
        set items [expr {[info exists ::rmg::lb($p,items)] ? $::rmg::lb($p,items) : {}}]
        set sel [expr {[info exists ::rmg::lb($p,sel)] ? $::rmg::lb($p,sel) : {}}]
        set i 0
        foreach it $items {
            lappend out [join [list $col $i [expr {$i in $sel}] $it] \t]
            incr i
        }
    }
    return [join $out \n]
}

# ---- the status bar (wrapper.tcl's title bar: caption, box / cursor position, DRC) ------
# wrapper.tcl is not loaded (-nowrapper); its title bar is drawn natively from these.
namespace eval ::rmg { variable drc; array set drc {state idle count 0 gen 0} }
# magic.tcl's drcstate is a stub; background DRC calls it (DRCcontin.c) when busy / idle
proc magic::drcstate {status} {
    set ::rmg::drc(state) $status
    if {$status eq "idle"} {
        catch {set ::rmg::drc(count) [*bypass drc list count total]}
    }
    incr ::rmg::drc(gen)
}
# errors found before the window opened: a start-up file or script loaded the layout
catch {if {[drc status]} {magic::drcstate idle}}
# caption and box of the current window (wrapper.tcl captions / boxview), DRC state
proc ::rmg::status {} {
    set caption [windowcaption]
    set loaded [lindex $caption 0]
    if {[lindex $caption 1] eq "EDITING"} {
        set editing [lindex $caption 2]
    } else {
        set editing $caption
    }
    if {[catch {set ::Opts(tool)} tool]} { set tool box }
    set box "no box"
    if {[box exists]} {
        set u [units list]
        units microns noprint
        set b [box values]
        units {*}$u
        set b [lmap v $b {expr {$v == int($v) ? int($v) : $v}}]
        set box [format "box (%+g %+g) to (%+g %+g) microns" {*}$b]
    }
    return [list "Loaded: $loaded   Editing: $editing   Tool: $tool   Technology: [tech name]" \
        $box [expr {[drc status] ? $::rmg::drc(state) : "off"}] $::rmg::drc(count) $::rmg::drc(gen)]
}
# the pointer's position (wrapper.tcl cursorview): microns, and from the box's lower left
proc ::rmg::cursortext {} {
    set c [cursor microns]
    lassign $c x y
    if {[box exists]} {
        set u [units list]
        units microns noprint
        lassign [box position] bx by
        units {*}$u
        set dx [expr {$x - $bx}]; set dy [expr {$y - $by}]
        foreach v {dx dy} { if {[set $v] == int([set $v])} { set $v [expr {int([set $v])}] } }
        return [format "(%+g %+g) %+g %+g microns" $x $y $dx $dy]
    }
    return [format "(%+g %+g) microns" $x $y]
}
