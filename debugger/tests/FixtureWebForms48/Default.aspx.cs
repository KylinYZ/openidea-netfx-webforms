using System;
using System.Web.UI;

namespace FixtureWebForms
{
    public partial class DefaultPage : Page
    {
        protected void Page_Load(object sender, EventArgs e)
        {
            string greeting = "Hello";
            int count = 42;
            var item = new CalcItem { Name = "WebForms", Value = count };
            item.Label = "Example";
            int[] arr = new[] { count, 84 };
            int doubled = CalcService.DoubleValue(count); // BP_PAGE_LOAD
            Result.Text = greeting + " " + item.Name + ": " + count + " -> " + doubled; // BP_AFTER_STEP
        }
    }
}
