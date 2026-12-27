using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Input;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.Json;
using System.Security.Cryptography;
using Microsoft.Win32;

namespace Nexplay;

public record Item(string id, string url, string key, bool revoked, string? title, string? version, string? previous)
{
    public bool Builtin => id.StartsWith('@');
    public bool Ready => !revoked && (Builtin || version != null);
    public string Name => title ?? new Uri(url).Host;
    public string Source => Builtin ? "NEXPLAY    /    "+url : url;
    public string VersionLabel => version == null ? "" : "v"+version;
    public string Status => revoked ? "●  失効済み" : Ready ? "●  起動可能" : "○  未取得";
    public string StatusColor => revoked ? "#FF947C" : Ready ? "#70E5CD" : "#B6C1D7";
    public Brush Image => Covers.For(id=="@alpine"?0:Builtin?1:2);
}

public partial class MainWindow : Window
{
    static readonly string Host = Path.Combine(AppContext.BaseDirectory, "nexplay.exe");
    static readonly string[] Groups = ["すべて", "取得済み", "配信コンテンツ", "ベンチマーク"];
    readonly List<Item> library = new();
    readonly List<Button> buttons = new();
    int group;
    bool busy;
    Item? Selected => Items.SelectedItem as Item;

    [STAThread]
    public static void Main() => new Application().Run(new MainWindow());

    public MainWindow()
    {
        InitializeComponent();
        for (int i=0;i<Groups.Length;i++)
        {
            var line=new StackPanel { Orientation=Orientation.Horizontal };
            line.Children.Add(new TextBlock {Text=new[]{"\uE80A","\uE896","\uE774","\uE9D9"}[i],
                FontFamily=new FontFamily("Segoe MDL2 Assets"),FontSize=16,VerticalAlignment=VerticalAlignment.Center,Margin=new Thickness(0,0,13,0)});
            line.Children.Add(new TextBlock{Text=Groups[i]});
            var button=new Button{Content=line,HorizontalContentAlignment=HorizontalAlignment.Left,
                Padding=new Thickness(13,12,0,12), Margin=new Thickness(0,0,0,5)};
            int tab=i;
            button.Click+=(_,_)=>{group=tab;Search.Clear();Filter();};
            Nav.Children.Add(button);
            buttons.Add(button);
        }
        Loaded+=async (_,_)=>await Execute(async ()=>{
            await LoadItems();
            Message("起動時に更新を確認します。  /  署名済みコンテンツはオフラインでも起動できます。");
        });
    }

    static async Task<string> Run(params string[] args)
    {
        var info=new ProcessStartInfo(Host){UseShellExecute=false,CreateNoWindow=true,
            RedirectStandardOutput=true,RedirectStandardError=true,
            StandardOutputEncoding=Encoding.UTF8,StandardErrorEncoding=Encoding.UTF8};
        foreach(var arg in args) info.ArgumentList.Add(arg);
        using var proc=Process.Start(info) ?? throw new IOException("起動できませんでした。");
        var output=proc.StandardOutput.ReadToEndAsync();
        var error=proc.StandardError.ReadToEndAsync();
        await proc.WaitForExitAsync();
        string result=await output, errors=await error;
        if(proc.ExitCode!=0) throw new IOException("処理に失敗しました。 "+errors.Trim());
        return result;
    }

    async Task LoadItems()
    {
        string? id=Selected?.id;
        var list=JsonSerializer.Deserialize<List<Item>>(await Run("library","list"))!;
        library.Clear();
        library.AddRange(list.OrderBy(x=>x.revoked).ThenBy(x=>x.Name));
        library.Add(new("@alpine","地形・LOD・衝突判定","",false,"Alpine Run",null,null));
        library.Add(new("@cube","インスタンシング・3D 描画","",false,"Cube Field",null,null));
        Filter(id);
    }

    void Filter(string? keep=null)
    {
        for(int i=0;i<buttons.Count;i++){
            buttons[i].Background=i==group?new SolidColorBrush(Color.FromRgb(31,56,62)):Brushes.Transparent;
            buttons[i].Foreground=i==group?Brushes.Aquamarine:Brushes.LightSteelBlue;
        }
        var list=library.Where(x=>group switch{1=>x.Ready && !x.Builtin,2=>!x.Builtin,3=>x.Builtin,_=>true})
            .Where(x=>(x.Name+" "+x.Source).Contains(Search.Text.Trim(),StringComparison.OrdinalIgnoreCase)).ToList();
        Items.ItemsSource=list;
        Items.SelectedItem=list.FirstOrDefault(x=>x.id==keep)??list.FirstOrDefault();
        Section.Text=Groups[group];
        Count.Text=list.Count+" 件";
        Display();
    }
    void SearchChanged(object sender,TextChangedEventArgs args){
        if(!IsLoaded)return;
        Hint.Visibility=Search.Text.Length==0?Visibility.Visible:Visibility.Collapsed;
        Filter();
    }
    void SelectItem(object sender,SelectionChangedEventArgs args)=>Display();
    static Visibility Show(bool visible)=>visible?Visibility.Visible:Visibility.Collapsed;
    void Display()
    {
        var item=Selected;
        Art.Background=item?.Image??Covers.For(2);
        Category.Text=item==null?"N E X P L A Y":item.Builtin?"B E N C H M A R K":item.revoked?"R E V O K E D":"L I B R A R Y";
        Heading.Text=item?.Name??"コンテンツがありません";
        Subtitle.Text=item?.Source??"検索条件を変更するか、配信元を追加してください。";
        Play.Visibility=Show(item!=null);
        Play.Content=item?.Ready==true?"▶    起動":"↓    取得して起動";
        Play.IsEnabled=!busy && item?.revoked==false;
        Offline.Visibility=Show(item?.version!=null && item.Ready);
        Undo.Visibility=Show(item?.previous!=null && item.Ready);
        Undo.Content="v"+item?.previous+" に戻す";
        More.Visibility=Show(item?.Builtin==false);
        Offline.IsEnabled=Undo.IsEnabled=Add.IsEnabled=More.IsEnabled=Refresh.IsEnabled=!busy;
    }

    void Message(string text)
    {
        Note.Text=text.Replace('\n',' ');
        Note.ToolTip=text;
    }
    async Task Execute(Func<Task> action)
    {
        if(busy)return;
        busy=true;
        Display();
        try{await action();}
        catch(Exception e){Message(e.Message);}
        finally{busy=false;Display();}
    }
    void DoubleClick(object sender, MouseButtonEventArgs e){
        if(ItemsControl.ContainerFromElement(Items,e.OriginalSource as DependencyObject) is ListBoxItem) Launch(sender,e);
    }
    async void Launch(object sender,RoutedEventArgs e)=>await Start(false);
    async void Local(object sender,RoutedEventArgs e)=>await Start(true);
    Task Start(bool offline)=>Execute(async ()=>{
        if(Selected is not Item x || x.revoked)return;
        Message(x.Name+" を起動中…");
        string result=x.Builtin ? await Run(x.id=="@alpine"?["--play"]:[]) :
            await Run("run",offline?"--installed":"--registered",x.id);
        await LoadItems();
        Message(result.Contains("fallback=true") || result.Contains("rollback=")?
            "更新または検証に失敗したため、検証済みの旧版を使用しました。":x.Name+" を終了しました。");
    });
    async void CheckUpdates(object sender,RoutedEventArgs e)=>await Execute(async ()=>{
        await LoadItems();
        var targets=library.Where(x=>x.Ready && !x.Builtin).ToArray();
        var errors=new List<string>();
        int changed=0;
        foreach(var x in targets){
            Message(x.Name+" の更新を確認中…");
            try{if((await Run("library","update",x.id)).Contains("activated="))changed++;}
            catch(Exception err){errors.Add(x.Name+"  "+err.Message);}
        }
        await LoadItems();
        Message(errors.Count>0?"更新失敗。現在の版を維持しました。 "+string.Join("\n",errors):
            targets.Length==0?"更新対象はありません。配信元を追加してコンテンツを取得できます。":
            $"{targets.Length} 件を確認し、{changed} 件を更新しました。");
    });
    async void Rollback(object sender,RoutedEventArgs e)=>await Execute(async ()=>{
        if(Selected is not Item x || x.previous==null)return;
        if(!Confirm(x.Name+" を v"+x.previous+" に戻しますか？\n現在の版より新しい版が出るまで、戻した版を使用します。"))return;
        await Run("library","rollback",x.id);
        await LoadItems();
        Message("署名を確認し、v"+x.previous+" に戻しました。");
    });
    bool Confirm(string s)=>MessageBox.Show(this,s,"NEXPLAY",MessageBoxButton.YesNo,
        MessageBoxImage.Question,MessageBoxResult.No)==MessageBoxResult.Yes;

    async void Details(object sender,RoutedEventArgs e)=>await Execute(async ()=>{
        if(Selected is not Item x || x.Builtin)return;
        string info=x.Name+"\n"+x.url+"\n\n公開鍵 SHA-256\n"+x.key+"\n\n起動リンク\nnexplay://launch/"+x.id;
        if(x.revoked){MessageBox.Show(this,info,"失効済み");return;}
        var dialog=new Window{Title="配信元の詳細",Owner=this,Width=590,Height=336,ResizeMode=ResizeMode.NoResize,
            Background=Background,WindowStartupLocation=WindowStartupLocation.CenterOwner};
        var stack=new StackPanel{Margin=new Thickness(20)};
        stack.Children.Add(new TextBox{Text=info,IsReadOnly=true,TextWrapping=TextWrapping.Wrap,Height=204});
        var row=new StackPanel{Orientation=Orientation.Horizontal,Margin=new Thickness(0,14,0,0)};
        var copy=new Button{Content="起動リンクをコピー"};
        bool copied=false;
        copy.Click+=(_,_)=>{copied=true;dialog.DialogResult=false;};
        var revoke=new Button{Content="公開鍵を失効",Margin=new Thickness(14,0,0,0),Foreground=Brushes.LightSalmon};
        revoke.Click+=(_,_)=>{dialog.DialogResult=true;};
        row.Children.Add(copy);row.Children.Add(revoke);stack.Children.Add(row);dialog.Content=stack;
        bool? result=dialog.ShowDialog();
        if(result!=true){if(copied){Clipboard.SetText("nexplay://launch/"+x.id);Message("コピーしました。");}return;}
        if(!Confirm("この鍵を使うすべての配信元から起動できなくなります。失効は取り消せません。続けますか？"))return;
        await Run("keys","revoke",x.key);
        await LoadItems();
        Message("公開鍵を失効しました。");
    });
    async void AddSource(object sender,RoutedEventArgs e)=>await Execute(async ()=>{
        var dialog=new Window{Title="配信元を追加",Owner=this,Width=590,Height=280,ResizeMode=ResizeMode.NoResize,
            Background=Background,Foreground=Foreground,WindowStartupLocation=WindowStartupLocation.CenterOwner};
        var stack=new StackPanel{Margin=new Thickness(24)};
        var url=new TextBox{Margin=new Thickness(0,8,0,12)};
        stack.Children.Add(new TextBlock{Text="HTTPS マニフェストの URL",FontWeight=FontWeights.SemiBold});
        stack.Children.Add(url);
        var ca=new CheckBox{Content="専用 CA 証明書（PEM）を使用",Foreground=Foreground,Margin=new Thickness(0,4,0,20)};
        stack.Children.Add(ca);
        var next=new Button{Content="公開鍵を選択して確認",IsDefault=true};
        next.Click+=(_,_)=>dialog.DialogResult=true;
        stack.Children.Add(next);dialog.Content=stack;
        if(dialog.ShowDialog()!=true)return;
        var picker=new OpenFileDialog{Filter="Ed25519 公開鍵|*.der"};
        if(picker.ShowDialog(this)!=true)return;
        string key=picker.FileName;
        var args=new List<string>{"keys","add",key,url.Text.Trim()};
        if(ca.IsChecked==true){
            var cert=new OpenFileDialog{Filter="CA 証明書|*.pem"};
            if(cert.ShowDialog(this)!=true)return;
            args.AddRange(["--ca",cert.FileName]);
        }
        using var stream=File.OpenRead(key);
        if(stream.Length!=44)throw new IOException("Ed25519 DER 公開鍵を指定してください。");
        string hash=Convert.ToHexString(SHA256.HashData(stream));
        if(!Confirm("別経路で入手した公開鍵の SHA-256 と照合してください。\n\n"+hash+"\n\n"+url.Text.Trim()+"\n\nこの配信元を登録しますか？"))return;
        string result=await Run(args.ToArray());
        group=2; Search.Clear();
        await LoadItems();
        Filter(result.Trim().Split('/').Last());
        Message("配信元を登録しました。初回の起動時に署名を検証して取得します。");
    });
}
