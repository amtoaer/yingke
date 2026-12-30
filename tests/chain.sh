# Fresh test data from the HTTPS fixture. Exercise an actual EOF event.
wait_match 'session=1 ep=1 .*path=Direct' 40
worker=$(pgrep -P "$app" -f 'yingke-mpv.*--worker')
test "/proc/$worker/exe" -ef "$(dirname "$exe")/yingke-mpv"
key Right
sleep .8
key Right
wait_match 'player eof session=1 ep=1 ' 36
wait_match 'session=2 ep=2 .*path=Direct' 33
test "$(pgrep -P "$app" -f 'yingke-mpv.*--worker')" = "$worker"
key Right
sleep .7
key Right
sleep 1.1
key space
sleep 1.2
snap chain
key i
sleep 1
snap chain-metrics
