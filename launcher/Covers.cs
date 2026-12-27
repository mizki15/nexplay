using System.Windows;
using System.Windows.Media;

namespace Nexplay;

static class Covers
{
    static SolidColorBrush Ink(string color) => new((Color)ColorConverter.ConvertFromString("#" + color));
    static LinearGradientBrush Sky(string a, string b) => new(Ink(a).Color, Ink(b).Color, 90);
    static readonly Dictionary<int, Brush> Cache = new();

    // Original vector scenery. Keep the focal point on the right when cropped for thumbnails.
    public static Brush For(int index)
    {
        if (Cache.TryGetValue(index, out var cached)) return cached;
        var scene = new DrawingGroup { ClipGeometry = new RectangleGeometry(new Rect(0, 0, 960, 330)) };
        using (var d = scene.Open())
        {
            var rng = new Random(87);
            void Shape(string c, string path) => d.DrawGeometry(Ink(c), null, Geometry.Parse(path));
            if (index == 0)
            {
                var sky = Sky("585694", "FFCA99");
                sky.GradientStops.Add(new GradientStop(Ink("F88A7E").Color, .53));
                d.DrawRectangle(sky, null, new Rect(0,0,960,330));
                for (int i=0;i<95;i++)
                    d.DrawEllipse(Ink("88FFFFFF"),null,new Point(rng.Next(960),rng.Next(120)),.94,.94);
                d.DrawEllipse(Ink("22FFFFA9"),null,new Point(739,112),94,94);
                d.DrawEllipse(Ink("30FFFFB0"),null,new Point(739,112),76,76);
                d.DrawEllipse(Ink("FFF2BB"),null,new Point(739,112),58,58);
                Shape("77FFCBA3","M510 84L572 80 628 83 563 87Z M790 106L889 101 970 106 852 108Z M573 116L684 113 760 115 658 118Z");
                Shape("C67583","M0 260L408 103 475 169 563 128 620 172 692 147 734 177 797 136 840 157 950 75 960 340 0 340Z");
                Shape("635084","M0 255L304 71 407 156 446 128 462 135 505 93 532 111 589 42 620 80 634 78 711 173 734 165 765 185 866 94 900 109 960 52 960 340 0 340Z");
                Shape("F69C87","M589 42L620 80 634 78 711 173 670 141 650 139 626 105 635 133 602 104 608 88Z M505 93L532 111 492 152 516 112Z M866 94L900 109 830 162Z");
                Shape("FFE0BE","M589 42L574 81 555 90 546 112 489 169Z M589 42L620 80 634 78 659 110 630 90 626 97 601 73Z M505 93L520 103 500 103 466 135Z M866 94L827 146 830 127Z");
                Shape("493F70","M0 248L440 179 499 188 574 126 608 155 646 173 715 208 819 161 876 137 960 110 960 340 0 340Z");
                Shape("FFAE86","M400 217L805 210 731 224 645 226 795 239 620 290 442 264Z");
                Shape("AB7192","M466 223L663 220 625 225 729 227 676 233 747 244 596 285Z");
                Shape("FFD09F","M652 223L715 221 687 226 737 228 648 231 682 235 608 242 703 233 687 230 764 227Z");
                for (int layer=0;layer<3;layer++)
                {
                    var ink = Ink(new[]{"34365E","212A4B","101B32"}[layer]);
                    for (int x=0;x<965;x+=3)
                    {
                        double y=256+layer*46-Math.Abs(x-630)*(.29+layer*.09)+9*Math.Sin(x*.018+layer);
                        double h=(4+rng.NextDouble()*13)*(1+layer*.9);
                        d.DrawRectangle(ink,null,new Rect(x,y,4,350-Math.Min(y,350)));
                        for(int n=0;n<3;n++){
                            double a=h*(.09+.044*n), b=y-h+h*n*.23;
                            d.DrawGeometry(ink,null,Geometry.Parse(FormattableString.Invariant($"M{x} {b} L{x-a} {b+h*.56} {x+a} {b+h*.56}Z")));
                        }
                    }
                }
                Shape("18223A","M679 78l7 2 5 -5 -5 8Z M649 57l10 4 7 -6 -7 10Z M705 91l6 2 4 -4 -4 6Z");
            }
            else
            {
                bool cubes=index==1;
                d.DrawRectangle(cubes?Sky("24285F","4949A5"):Sky("123849","13766F"),null,new Rect(0,0,960,330));
                for(int row=0;row<16;row++)
                for(int col=0;col<15;col++)
                {
                    int x=680+(col-row)*37,y=36+(col+row)*17-(int)(53*Math.Cos(.68*col+.39*row));
                    string[] colors=cubes?new[]{"9F93FF","6550D3","403793"}:new[]{"6BE3CF","179F9F","186371"};
                    if((row+col)%8==0) colors=new[]{"FFE5A8","FF935D","CB5371"};
                    Shape(colors[0],$"M{x} {y}l36 17 -36 17 -36 -17Z");
                    Shape(colors[1],$"M{x} {y+34}l36 -17 0 75 -36 17Z");
                    Shape(colors[2],$"M{x} {y+34}l-36 -17 0 75 36 17Z");
                }
            }
        }
        var result=new DrawingBrush(scene){Stretch=Stretch.Fill};
        result.Freeze();
        return Cache[index]=result;
    }
}
