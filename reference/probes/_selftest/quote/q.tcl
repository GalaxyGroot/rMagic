set ::v {a {b} c}
puts [llength $::v]
puts "x[expr {1+1}]y"
set ::s "q\\{"
string length $::s
