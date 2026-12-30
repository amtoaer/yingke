wait_match 'session=1 ep=1 .*path=Direct' 42
key Right
sleep .75
key Right
wait_match 'player eof session=1 ep=1 ' 38
wait_match 'session=2 ep=2 .*audio=[0-9].*path=Direct' 39
wait_match 'comments session=2 count=18' 10
key space
sleep 1
snap business-next
