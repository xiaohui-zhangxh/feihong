#!/bin/zsh
# Fire a three-theme demo sequence at the running app.
PY="${0:A:h}/send.py"
python3 "$PY" --theme signal --icon '✦' --title '今晚 8 点发布窗口已确认' \
  --body '老板：
发布窗口定在今晚 20:00，相关同学已同步。回滚脚本与值班表放在同一份文档里，原定的评审改到明早 10:00，日历已更新，直接确认即可。'
sleep 6
python3 "$PY" --theme parchment --icon '⚜' --title '今晚 8 点发布窗口已确认' \
  --body '老板：
发布窗口定在今晚 20:00，相关同学已同步。回滚脚本与值班表放在同一份文档里，原定的评审改到明早 10:00，日历已更新，直接确认即可。'
sleep 6
python3 "$PY" --theme feather --icon '信' --title '发布之期已定' \
  --body '发布窗口定于今晚八时，诸事已备。回滚之策与值守名录，俱录于此。原定明晨十时之议，日历已改，祈确认。'
