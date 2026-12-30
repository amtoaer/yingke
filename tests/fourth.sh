# Import the second season, then explicitly navigate to its fourth episode.
wait_match 'session=1 ep=1 .*path=Direct' 40
worker=$(pgrep -P "$app" -f 'yingke-mpv.*--worker')
for i in 2 3 4;do
    key n
    wait_match "session=$i ep=$i .*path=Direct" 32
    test "$(pgrep -P "$app" -f 'yingke-mpv.*--worker')" = "$worker"
done
key Right
sleep 1
key Right
sleep 1
key space
sleep 1
snap fourth
