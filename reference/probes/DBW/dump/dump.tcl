# cell: scratch
box values 0 0 1 1
dump tut11d
box values 100 100 101 101
dump tut11d child 0 0 parent 200 200
select top cell
box values
