# SPDX-License-Identifier: MIT
# Magic's questions ("Really throw away all changes?", writeall's write / flush / skip ...).
# Magic asks them with Tk's tk_dialog, or prints them and reads a line from the terminal,
# and waits. The Magic thread cannot wait: the window (or an MCP client) sends its answer
# through the same thread. So an unanswered question is recorded, Magic gets the choice
# that changes nothing, and ::rmg::answer runs the command again with the answer.

namespace eval ::rmg {
    variable question {}    ;# text, choices, default, cmd, append (dict)
    variable question_new 0 ;# not shown yet
    variable answers {}     ;# text -> answer, while a command is run again
    variable answering 0
}

# The answer to TEXT, one of CHOICES ({} = any text).
proc ::rmg::ask {text choices default cmd {append 0}} {
    variable question
    variable question_new
    variable answers
    variable answering
    if {!$answering} { set answers {} }
    if {[dict exists $answers $text]} { return [dict get $answers $text] }
    # the first question of a command counts: the answer to it may change the others
    if {$question eq {} || (!$answering && [dict get $question cmd] ne $cmd)} {
        set question [dict create text $text choices $choices default $default \
            cmd $cmd append $append]
        set question_new 1
        puts "Waiting for an answer: [string trim $text]"
        if {[llength $choices]} { puts "(::rmg::answer [join $choices { | }])" }
    }
    foreach c {abort no cancel skip} {
        if {$c in $choices} { return $c }
    }
    return [expr {[llength $choices] ? $default : {}}]
}

# Answer the question asked last: runs its command again.
proc ::rmg::answer {value} {
    variable question
    variable answers
    variable answering
    if {$question eq {}} { error "there is no question to answer" }
    set q $question
    set choices [dict get $q choices]
    if {[llength $choices] && $value ni $choices} {
        error "the answers are: [join $choices {, }]"
    }
    set question {}
    set cmd [dict get $q cmd]
    if {[dict get $q append]} { return [uplevel #0 [linsert $cmd end $value]] }
    dict set answers [dict get $q text] $value
    set answering 1
    try {
        uplevel #0 $cmd
    } finally {
        set answering 0
        if {$question eq {}} { set answers {} }
    }
}

proc ::rmg::answer_none {} {
    set ::rmg::question {}
    set ::rmg::answers {}
}

# For the window: the question to show now, once ("" = none).
proc ::rmg::take_question {} {
    if {!$::rmg::question_new || $::rmg::question eq {}} { return {} }
    set ::rmg::question_new 0
    set q $::rmg::question
    return [join [list [string trim [dict get $q text]] [dict get $q default] \
        {*}[dict get $q choices]] \x1f]
}

# The Magic command that asks, with its words substituted: the frame around the caller's.
proc ::rmg::asker {fallback} {
    if {[catch {dict get [info frame -3] cmd} cmd]} { return $fallback }
    if {[string first \[ $cmd] < 0 && ![catch {uplevel 2 "list $cmd"} words]} {
        set cmd $words
    }
    # the frame of rMagic's own that runs a script is no Magic command
    if {[string match {::rmg::*} $cmd] || [string match {uplevel *} $cmd]} { return $fallback }
    return $cmd
}

if {[info commands ::tk_dialog] eq {}} {
    proc ::tk_dialog {win title text bitmap default args} {
        set c [::rmg::ask $text $args [lindex $args $default] [::rmg::asker {}]]
        return [lsearch -exact $args $c]
    }
}

# Magic reads a typed answer with `gets stdin` (TxGetLine), the question printed before it.
if {[info commands ::rmg::gets] eq {}} {
    rename ::gets ::rmg::gets
    proc ::gets {args} {
        if {$args eq {stdin}} { return [::rmg::getline [::rmg::asker {}]] }
        uplevel 1 [list ::rmg::gets {*}$args]
    }
}
proc ::rmg::getline {cmd} {
    flush stdout
    set lines [split [string trimright $::rmg::out] \n]
    set last [lindex $lines end]
    if {[string match {*\[yes\]} $last]} { return {} } ;# the default does
    if {[string match {Delete terminal (dterm)*} $last]} {
        # netlist window, cleanup: the line before says what is wrong
        regexp {\[(\w+)\]$} $last -> default
        if {$cmd eq {}} { set cmd cleanup }
        # (an answered question ends without a new line)
        regsub {^Delete terminal \(dterm\).*?\[\w+\] ?} [lindex $lines end-1] {} what
        return [::rmg::ask "$what\n$last" {dnet dterm skip abort} $default $cmd]
    }
    if {[string match {*: write, skip, or abort command? \[write\]} $last]} {
        if {$cmd eq {}} { set cmd writeall }
        return [::rmg::ask $last {write skip abort} write $cmd]
    }
    if {[string match {*\[no\]} $last] && $cmd ne {}} {
        return [::rmg::ask $last {no yes} no $cmd]
    }
    if {[string match {New net list name:} $last]} { return [::rmg::ask $last {} {} netlist 1] }
    return {}
}
