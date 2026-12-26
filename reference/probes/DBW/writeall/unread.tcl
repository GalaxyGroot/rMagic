# tut11c is used by tut11a but not read: its paint must survive
load tut11a
writeall force
load tut11c
select top cell
what -list
box values
