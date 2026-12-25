namespace CX.Framework;

/// <summary>Rows of <see cref="EngineLayout"/> for the examine panels: the creature, item, placeable, door and trap
/// panels (all <c>CGuiExaminePanel</c>) and the spell and feat panels, which share their layout but not their class.</summary>
public static unsafe partial class EngineLayout
{
    /// <summary>Virtual slot of <c>CGuiPanel::HandleModalEscKey()</c>, the engine's own close: an examine panel deactivates
    /// (and frees itself), a spell or feat panel deactivates and is then deleted. Linux slot 41, Windows slot 40; the
    /// Windows bodies are rva 0x76ba80 (examine), 0x9c86d0 (spell) and 0x9c86a0 (feat).</summary>
    public static readonly int ModalPanelEscSlot = Field("CGuiModalPanel", "vtbl.HandleModalEscKey", Expect.VtblSlot, sig: "int()");
    /// <summary>Virtual slot of <c>CAurString::SetTextWrapping(bool)</c>. With it off, <c>AddLine</c> keeps each line it is
    /// given whole, so a panel's lines read back as the ones the server and the engine wrote.</summary>
    public static readonly int AurStringSetTextWrappingSlot = Field("CAurString", "vtbl.SetTextWrapping", Expect.VtblSlot, sig: "void(byte on)");

    /// <summary>CGuiExaminePanel -&gt; its embedded name label.</summary>
    public static readonly int ExaminePanelName = Field<CX.Engine.CGuiLabel>("CGuiExaminePanel", "name", embedded: true);
    /// <summary>CGuiExaminePanel -&gt; the read-only box every line of the panel is added to.</summary>
    public static readonly int ExaminePanelDescription = Field<CX.Engine.CGuiEdit>("CGuiExaminePanel", "description", embedded: true);
    /// <summary>CGuiExaminePanel -&gt; the examined object's id.</summary>
    public static readonly int ExaminePanelObject = Field<uint>("CGuiExaminePanel", "objectId");

    /// <summary>CGuiExamineItem -&gt; non-zero when the panel offers its Identify button (Lore can try, or a store sells it).</summary>
    public static readonly int ExamineItemCanIdentify = Field<int>("CGuiExamineItem", "canIdentify");

    /// <summary>CSpellInfoPanel -&gt; the <c>CNWSpell*</c> it describes.</summary>
    public static readonly int SpellInfoSpell = Field<CX.Engine.CNWSpell>("CSpellInfoPanel", "spell");
    /// <summary>CSpellInfoPanel -&gt; its embedded text box.</summary>
    public static readonly int SpellInfoText = Field<CX.Engine.CGuiEdit>("CSpellInfoPanel", "text", embedded: true);
    /// <summary>CSpellInfoPanel -&gt; its embedded title label.</summary>
    public static readonly int SpellInfoTitle = Field<CX.Engine.CGuiLabel>("CSpellInfoPanel", "title", embedded: true);

    /// <summary>CFeatInfoPanel -&gt; its embedded text box.</summary>
    public static readonly int FeatInfoText = Field<CX.Engine.CGuiEdit>("CFeatInfoPanel", "text", embedded: true);
    /// <summary>CFeatInfoPanel -&gt; its embedded title label.</summary>
    public static readonly int FeatInfoTitle = Field<CX.Engine.CGuiLabel>("CFeatInfoPanel", "title", embedded: true);
    /// <summary>CFeatInfoPanel -&gt; the feat's icon, a 16-byte <c>CResRef</c> its constructor copies in.</summary>
    public static readonly int FeatInfoIcon = Field<byte>("CFeatInfoPanel", "icon", count: 16);
}
