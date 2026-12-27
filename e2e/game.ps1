# 화면을 계속 그리다가 10초마다 잠깐 멈추는 창
Add-Type -AssemblyName PresentationFramework
$w = New-Object Windows.Window -Property @{ Title = 'fake game'; WindowStyle = 'None'; WindowState = 'Maximized'; Topmost = $true }
$t = New-Object Windows.Controls.TextBlock -Property @{ FontSize = 90 }
$w.Content = $t
$script:next = [DateTime]::Now.AddSeconds(30)
[Windows.Media.CompositionTarget]::add_Rendering({
  $t.Text = [DateTime]::Now.ToString('ss.fff')
  if ([DateTime]::Now -gt $script:next) { $script:next = [DateTime]::Now.AddSeconds(10); Start-Sleep -Milliseconds 400 }
})
$w.add_Loaded({ $w.Activate() })
$w.ShowDialog()
