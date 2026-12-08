namespace FixtureWebForms
{
    public class CalcBase
    {
        public int BaseValue = 7;
    }
    public sealed class CalcItem : CalcBase
    {
        public string Name;
        public int Value;
        public string Label { get; set; }
    }
    public static class CalcService
    {
        public static int DoubleValue(int value)
        {
            int result = value * 2;
            return result;
        }
    }
}
