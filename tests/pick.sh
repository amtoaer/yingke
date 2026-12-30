# Select a public episode from the cached library without replaying the first two.
sleep 3
snap public-library
click 321 333
sleep 1
snap public-detail
click 540 509
wait_match 'session=1 ep=4 .*size=352x256 path=Direct' 48
sleep .5
key Right
sleep 1.8
key Right
sleep 1.8
key space
sleep 1.5
snap serial-fourth
echo 'PASS episode 4 from the library detail page'
