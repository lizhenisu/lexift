using System;
using System.Collections.Generic;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Automation.Provider;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;

namespace Lexift.SelectionTests
{
    // A controlled composite, not a claim about WPF's default selection
    // support. The adapter joins two *actual* TextBox automation ranges.
    // The reader must get all text and geometry through the cross-process
    // UIA interface. The test independently measures the rendered carets.
    sealed class Card : StackPanel
    {
        public readonly TextBox[] Lines = new TextBox[3];
        public int Selections;
        public int Forbidden;

        public Card()
        {
            Focusable = true;
            Margin = new Thickness(18);
            var rows = new[] { "Prefix First 测试 84 outside", "Never selected 72", "Before Final 97 after" };
            for (int i = 0; i < rows.Length; i++) {
                var line = new TextBox {
                    Text = rows[i], FontFamily = new FontFamily("Segoe UI"), FontSize = 20,
                    Height = 44, VerticalContentAlignment = VerticalAlignment.Center,
                    Padding = new Thickness(4), IsReadOnly = true, IsUndoEnabled = false,
                    Focusable = false, IsInactiveSelectionHighlightEnabled = true
                };
                Lines[i] = line;
                Children.Add(line);
            }
            PreviewKeyDown += (_, e) => { ++Forbidden; e.Handled = true; };
            DataObject.AddCopyingHandler(this, (_, e) => { ++Forbidden; e.CancelCommand(); });
        }

        protected override AutomationPeer OnCreateAutomationPeer() => new CardPeer(this);
    }

    sealed class CardPeer : FrameworkElementAutomationPeer, ITextProvider
    {
        readonly Card card;
        public CardPeer(Card card) : base(card) { this.card = card; }
        protected override string GetClassNameCore() => "LexiftSelectionCard";
        protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Document;
        public override object GetPattern(PatternInterface pattern) =>
            pattern == PatternInterface.Text ? this : base.GetPattern(pattern);

        public SupportedTextSelection SupportedTextSelection => SupportedTextSelection.Multiple;

        public ITextRangeProvider[] GetSelection()
        {
            ++card.Selections;
            var ranges = new List<ITextRangeProvider>(2);
            foreach (var line in card.Lines) {
                if (line.SelectionLength == 0) continue;
                var peer = UIElementAutomationPeer.CreatePeerForElement(line);
                var provider = (ITextProvider)peer.GetPattern(PatternInterface.Text);
                var selected = provider.GetSelection();
                if (selected == null || selected.Length != 1) throw new InvalidOperationException("expected one field selection");
                ranges.Add(selected[0]);
            }
            return ranges.ToArray();
        }

        Exception Unrelated()
        {
            ++card.Forbidden;
            return new NotSupportedException("only explicit selection queries are allowed");
        }
        public ITextRangeProvider DocumentRange => throw Unrelated();
        public ITextRangeProvider[] GetVisibleRanges() => throw Unrelated();
        public ITextRangeProvider RangeFromChild(IRawElementProviderSimple child) => throw Unrelated();
        public ITextRangeProvider RangeFromPoint(Point point) => throw Unrelated();
    }

    public sealed class Disjoint : IDisposable
    {
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern IntPtr GetFocus();
        [DllImport("user32.dll")] static extern bool IsWindow(IntPtr hwnd);
        [DllImport("user32.dll")] static extern int GetDpiForWindow(IntPtr hwnd);

        readonly Window window;
        readonly Card card;
        readonly string title;
        readonly int dpi;
        public IntPtr Root { get; }
        public IntPtr Edit => Root;
        public int Queries => card.Selections;
        bool closed;

        public Disjoint(string tag, int dpi)
        {
            if ((dpi != 96 && dpi != 120) || !Guid.TryParseExact(tag, "N", out _))
                throw new ArgumentException("invalid test case");
            this.dpi = dpi;
            title = "Lexift controlled range " + tag;
            card = new Card();
            window = new Window {
                Title = title, Width = 570, Height = 250, Content = card,
                WindowStartupLocation = WindowStartupLocation.CenterScreen, ShowInTaskbar = false
            };
            try {
                window.Show();
                Root = new WindowInteropHelper(window).Handle;
                Wait();
                if (GetForegroundWindow() != Root || !IsWindow(Root))
                    throw new InvalidOperationException("inactive test window");
            } catch {
                window.Close();
                throw;
            }
        }

        public void Select()
        {
            Wait();
            window.UpdateLayout();
            if (window.Title != title || GetForegroundWindow() != Root || !card.Focus())
                throw new InvalidOperationException("could not focus composite");
            card.Lines[0].Select(7, "First 测试 84".Length);
            card.Lines[2].Select(7, "Final 97".Length);
            Wait();
            Verify();
        }

        // Keep the owner STA servicing WPF dispatcher and COM requests.
        public void Wait()
        {
            var loop = new DispatcherFrame();
            var timer = new DispatcherTimer(DispatcherPriority.Normal) { Interval = TimeSpan.FromMilliseconds(12) };
            EventHandler done = (_, _) => loop.Continue = false;
            timer.Tick += done;
            timer.Start();
            try { Dispatcher.PushFrame(loop); }
            finally { timer.Stop(); timer.Tick -= done; }
        }

        public void Verify()
        {
            if (closed || window.Title != title || GetForegroundWindow() != Root || GetFocus() != Root ||
                Keyboard.FocusedElement != card || GetDpiForWindow(Root) != dpi || card.Forbidden != 0 ||
                card.Lines[0].SelectedText != "First 测试 84" || card.Lines[1].SelectionLength != 0 ||
                card.Lines[2].SelectedText != "Final 97") throw new InvalidOperationException("card changed");
        }

        public string Plan()
        {
            Verify();
            var plan = new List<int>(22);
            void Pair(Point p)
            {
                plan.Add(checked((int)Math.Round(p.X)));
                plan.Add(checked((int)Math.Round(p.Y)));
            }
            var origin = window.PointToScreen(new Point());
            var end = window.PointToScreen(new Point(window.ActualWidth, window.ActualHeight));
            Pair(origin);
            Pair(new Point(end.X - origin.X, end.Y - origin.Y));
            void Character(int row, int index)
            {
                var box = card.Lines[row];
                var left = box.GetRectFromCharacterIndex(index, false);
                var right = box.GetRectFromCharacterIndex(index, true);
                if (left.IsEmpty || right.IsEmpty || right.Left <= left.Left || left.Height <= 0)
                    throw new InvalidOperationException("no rendered character");
                Pair(box.PointToScreen(new Point((left.Left + right.Left) / 2, left.Top + left.Height / 2)));
            }
            foreach (int i in new[] { 0, 2 }) {
                var box = card.Lines[i];
                Character(i, box.SelectionStart);
                Character(i, box.SelectionStart + box.SelectionLength - 1);
            }
            Character(0, card.Lines[0].SelectionStart + card.Lines[0].SelectionLength + 2);
            Character(1, 4);
            Character(2, 2);
            Character(0, 2);
            Character(2, card.Lines[2].SelectionStart + card.Lines[2].SelectionLength + 2);
            return string.Join(" ", plan.ConvertAll(value => value.ToString(CultureInfo.InvariantCulture)));
        }

        public void Dispose()
        {
            if (closed) return;
            closed = true;
            window.Close();
            Wait();
            if (IsWindow(Root)) throw new InvalidOperationException("card did not retire");
        }
    }
}
