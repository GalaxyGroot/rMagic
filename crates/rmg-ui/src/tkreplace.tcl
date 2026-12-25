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

# Tcl 9 resolves a relative qualified variable name ($ns::v inside namespace ::ns) only
# relative to the current namespace (TIP 278), where Tcl 8 also tried the global one.
# PDK scripts written for Tcl 8 (IHP: $sg13g2::ruleset inside namespace sg13g2) then fail
# in C Magic on Tcl 9 too. For each global namespace whose procedures refer to $ns::... or
# ${ns::..., link ::ns::ns::v to ::ns::v, so those names resolve as in Tcl 8.
proc ::rmg::tcl8_nsvars {} {
    if {![package vsatisfies [info patchlevel] 9-]} return
    foreach ns [namespace children ::] {
        set t [namespace tail $ns]
        if {$t in {rmg tcl oo zlib}} continue
        set uses 0
        foreach p [info procs ${ns}::*] {
            set b [info body $p]
            if {[string first "\$${t}::" $b] >= 0 || [string first "\$\{${t}::" $b] >= 0} {
                set uses 1
                break
            }
        }
        if {!$uses} continue
        foreach v [info vars ${ns}::*] {
            set n [namespace tail $v]
            namespace eval ${ns}::$t [list namespace upvar $ns $n $n]
        }
    }
}

# run once, after start-up (the .magicrc has loaded the PDK by then)
proc ::rmg::pdk_init {} {
    ::rmg::tcl8_nsvars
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

# ---- key bindings (Options ▸ Key Bindings, keybind.rs) --------------------------------------
# Magic's key bindings are its macros, one set per tool (tools.tcl: box, wiring, nettool,
# pick). `macro KEY CMD` defines in the current tool's set, so a binding of another tool is
# set by switching to it and back. The defaults are what Magic has after start-up
# (::rmg::kb_snapshot, before the user's file); the user's file
# (~/.rmagic/keybindings.tcl) holds the differences as ::rmg::kb_set lines.

namespace eval ::rmg { variable kb_default; array set kb_default {} }

proc ::rmg::kb_tools {} {
    set out {}
    foreach t {box wiring nettool pick} {
        if {![catch {macro $t list} l] && [llength $l] > 0} { lappend out $t }
    }
    return $out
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

proc ::rmg::kb_snapshot {} {
    foreach t [::rmg::kb_tools] { set ::rmg::kb_default($t) [::rmg::kb_list $t] }
}

# set (or with an empty command, remove) a binding of `tool`. A removed binding becomes
# "#" (a Tcl comment: does nothing): Magic's `macro KEY ""` deletes the macro but leaves an
# empty slot that makes `macro list` stop there, hiding every binding after it.
proc ::rmg::kb_set {tool key cmd {interactive 0}} {
    if {$cmd eq {}} { set cmd "#"; set interactive 0 }
    set cur box
    if {[info exists ::Opts(tool)]} { set cur $::Opts(tool) }
    if {$tool ne $cur} { magic::tool $tool }
    set verb [expr {$interactive ? "imacro" : "macro"}]
    set r [catch {$verb $key $cmd} e]
    if {$tool ne $cur} { magic::tool $cur }
    if {$r} { error $e }
    # Magic ignores a key name it does not know (it only prints a message); the name it
    # lists may differ from the one given (XK_a / a), so look for the command
    if {$cmd ni [dict values [macro $tool list]]} {
        error "\"$key\" is not a key name Magic knows (examples: a, XK_F5, Control_XK_s, Shift_Button1)"
    }
    return {}
}

# the differences from the defaults, as ::rmg::kb_set lines (the user's file)
proc ::rmg::kb_changes {} {
    set out {}
    foreach t [::rmg::kb_tools] {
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
                lappend out [list ::rmg::kb_set $t $k {*}$vi]
            }
        }
        dict for {k vi} $def {
            if {![dict exists $cur $k]} { lappend out [list ::rmg::kb_set $t $k {}] }
        }
    }
    return [join $out \n]
}

# write the differences to the user's file (Options ▸ Key Bindings saves through this)
proc ::rmg::kb_save {path} {
    file mkdir [file dirname $path]
    set f [open $path w]
    puts $f "# rMagic key bindings (Options ▸ Key Bindings): changes from Magic's start-up"
    puts $f "# bindings, one per line: ::rmg::kb_set tool key command ?interactive?"
    puts $f "# (command \"#\" = removed). Loaded when rMagic starts."
    puts $f [::rmg::kb_changes]
    close $f
}

# back to the defaults: one tool, or all
proc ::rmg::kb_reset {{tool {}}} {
    foreach l [split [::rmg::kb_changes] \n] {
        if {$l eq {}} continue
        set t [lindex $l 1]
        set k [lindex $l 2]
        if {$tool ne {} && $t ne $tool} continue
        set v {}; set i 0
        foreach dl [split $::rmg::kb_default($t) \n] {
            lassign [split $dl \t] dk dv di
            if {$dk eq $k} { set v $dv; set i $di }
        }
        ::rmg::kb_set $t $k $v $i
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
        $box $::rmg::drc(state) $::rmg::drc(count)]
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
